// SPDX-License-Identifier: GPL-3.0-only
//! Drives the TUI headless (ratatui `TestBackend`) against Navidrome and gonic.
//! Runs only with `scripts/e2e-servers.sh`, see `crates/e2e`.

mod common;

use common::{Harness, local_folders};
use crossterm::event::KeyCode;
use infrasonic_core::config::Playback;
use infrasonic_core::settings::{Group, Section};
use infrasonic_core::{Config, Session};
use infrasonic_e2e::{Server, null_output, servers};
use infrasonic_tui::app::View;
use infrasonic_tui::pages::settings::GROUPS;

async fn check(server: &Server) {
    let playback = Playback {
        sync_queue: false,
        scrobble: false,
        ..Playback::default()
    };
    let session = Session::connect(
        &server.name,
        &server.profile(),
        playback.clone(),
        null_output(10.0),
    )
    .await
    .expect("connect");
    let config = Config {
        playback,
        local: local_folders(),
        ..Config::default()
    };
    let mut h = Harness::new(&server.name, session, config);
    h.settle().await;

    // The sections in their order, Albums first with all albums.
    let s = h.wait_for("Formats Live").await;
    assert!(
        s.contains("1 Albums") && s.contains("8 Bookmarks"),
        "{}:\n{s}",
        h.name
    );
    assert!(
        s.contains("Black Album") && s.contains("Sine Studies"),
        "{}:\n{s}",
        h.name
    );
    // `]` switches to the next album list.
    h.key(KeyCode::Char(']'));
    h.wait_for("Random").await;
    h.key(KeyCode::Char('['));
    h.wait_for("All  ‹ [ ] ›").await;

    // Artists: filter to the artist, open its album and play from the first song.
    h.key(KeyCode::Char('2'));
    h.wait_for("Black Noise Collective").await;
    h.key(KeyCode::Char('f'));
    h.chars("codec");
    h.key(KeyCode::Enter);
    h.wait_for("Formats Live").await;
    h.key(KeyCode::Enter);
    h.settle().await;
    h.key(KeyCode::Enter);
    h.wait_for("MP3 Song").await;
    h.key(KeyCode::Enter);
    let s = h.wait_for("▶ MP3 Song").await;
    assert!(s.contains("The Codec Quartet"), "{}:\n{s}", h.name);

    // Queue: the album (Navidrome files the AAC song under its own album, so three or four
    // songs); remove the last one.
    h.key(KeyCode::Char('w'));
    let n = h.app.snap.queue.len();
    assert!((3..=4).contains(&n), "{}: {n} songs", h.name);
    let s = h.wait_for(&format!("Queue · {n} songs")).await;
    assert!(s.contains("Opus Song"), "{}:\n{s}", h.name);
    h.key(KeyCode::Char('G'));
    h.key(KeyCode::Char('d'));
    let s = h.wait_for(&format!("Queue · {} songs", n - 1)).await;
    assert!(!s.contains("Opus Song") || n == 4, "{}:\n{s}", h.name);

    // Save the queue as a playlist, see it on the playlists page, delete it again.
    let name = format!("tui-{}-{}", h.name, std::process::id());
    h.key(KeyCode::Char('s'));
    h.wait_for("Save queue as playlist").await;
    h.chars(&name);
    h.key(KeyCode::Enter);
    h.settle().await;
    h.key(KeyCode::Char('5'));
    h.settle().await;
    h.wait_for(&name).await;
    h.key(KeyCode::Char('f'));
    h.chars(&name);
    h.key(KeyCode::Enter);
    h.settle().await;
    let s = h.wait_for("MP3 Song").await;
    assert!(s.contains("Vorbis Song"), "{}:\n{s}", h.name);
    h.key(KeyCode::Char('d'));
    h.wait_for("Delete playlist").await;
    h.key(KeyCode::Char('y'));
    h.settle().await;
    h.key(KeyCode::Esc);
    let s = h.screen();
    assert!(!s.contains(&name), "{}: playlist not deleted:\n{s}", h.name);

    // Search, then star and unstar a song.
    h.key(KeyCode::Char('/'));
    assert!(h.app.search.editing);
    h.chars("black");
    h.key(KeyCode::Enter);
    h.settle().await;
    let s = h.wait_for("Black Hole").await;
    assert!(s.contains("Black Noise Collective"), "{}:\n{s}", h.name);
    h.app.search.focus = 2;
    h.app.search.columns[2].select_where(|e| e.name() == "Black Hole");
    let id = h.app.search.columns[2]
        .selected()
        .expect("song")
        .id()
        .to_string();
    h.key(KeyCode::Char('y'));
    h.settle().await;
    let starred = h
        .app
        .session
        .client()
        .get_starred2()
        .await
        .expect("starred");
    assert!(starred.song.iter().any(|s| s.id == id), "{}", h.name);
    assert!(h.app.search.columns[2].selected().expect("song").starred());
    h.wait_for("Black Hole · Black Noise Collective · 0:03 ♥")
        .await;
    h.key(KeyCode::Char('y'));
    h.settle().await;
    let starred = h
        .app
        .session
        .client()
        .get_starred2()
        .await
        .expect("starred");
    assert!(!starred.song.iter().any(|s| s.id == id), "{}", h.name);

    // Rate the song, see the rating, remove it again.
    h.key(KeyCode::Char('*'));
    h.wait_for("Rate Black Hole").await;
    h.key(KeyCode::Char('4'));
    h.settle().await;
    h.wait_for("Black Hole 4/5 · Black Noise Collective · 0:03")
        .await;
    let c = h.app.session.client();
    assert_eq!(c.get_song(&id).await.expect("song").user_rating, Some(4));
    h.key(KeyCode::Char('*'));
    h.key(KeyCode::Char('0'));
    h.settle().await;
    let c = h.app.session.client();
    let r = c.get_song(&id).await.expect("song").user_rating;
    assert!(r.is_none_or(|r| r == 0), "{}: {r:?}", h.name);

    // Command palette: an action by its description, and a command with an argument.
    h.key(KeyCode::Char(':'));
    h.wait_for("Command").await;
    h.chars("volume 40");
    h.key(KeyCode::Enter);
    h.wait_for("vol 40%").await;
    h.key(KeyCode::Char(':'));
    h.chars("redraw");
    h.wait_for("Redraw the screen").await;
    h.key(KeyCode::Enter);
    assert!(h.app.overlay.is_none());
    h.key(KeyCode::Char(':'));
    h.chars("language de");
    h.key(KeyCode::Enter);
    h.wait_for("2 Künstler").await;
    h.key(KeyCode::Char(':'));
    h.chars("language en");
    h.key(KeyCode::Enter);
    h.wait_for("2 Artists").await;

    // Songs: every song, a page at a time.
    h.key(KeyCode::Char('3'));
    h.settle().await;
    let s = h.wait_for("Opus Song").await;
    assert!(
        s.contains("Black Hole") && s.contains("All songs"),
        "{}:\n{s}",
        h.name
    );

    // Albums of a year from the command palette.
    h.key(KeyCode::Char(':'));
    h.chars("years 2023");
    h.key(KeyCode::Enter);
    assert_eq!(h.app.view, View::Section(Section::Albums));
    h.settle().await;
    h.wait_for("Black Album").await;

    // Local music next to the server's.
    h.key(KeyCode::Char('7'));
    assert_eq!(h.app.view, View::Section(Section::Local));
    h.wait_for("Waves").await;

    // Lyrics of the playing song (the test files have none).
    h.key(KeyCode::Char('L'));
    assert_eq!(h.app.view, View::Lyrics);
    h.settle().await;
    h.wait_for("No lyrics for this song").await;

    // Help.
    h.key(KeyCode::Char('?'));
    h.wait_for("Keys").await;
    h.key(KeyCode::Esc);

    // The error report, next to the log file, from Settings › Troubleshooting.
    h.key(KeyCode::F(9));
    let troubleshooting = GROUPS.iter().position(|g| *g == Group::Troubleshooting);
    h.app
        .settings
        .groups
        .set_cursor(troubleshooting.expect("Troubleshooting"));
    h.wait_for("e saves an error report").await;
    h.key(KeyCode::Char('e'));
    h.wait_for("Error report saved to").await;
    let report = std::fs::read_dir(h.dir.path())
        .expect("dir")
        .filter_map(Result::ok)
        .find(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("infrasonic-report-")
        })
        .expect("a report");
    let text = std::fs::read_to_string(report.path()).expect("report");
    assert!(text.starts_with("infrasonic error report"), "{text}");
    assert!(text.contains("App: infrasonic"), "{text}");
    assert!(
        text.contains("Server: ") && !text.contains("Server: offline"),
        "{text}"
    );
    assert!(text.contains("\nScrobbles: "), "{text}");
    assert!(text.contains("== Log =="), "{text}");
    h.key(KeyCode::Char('q'));
    assert!(h.app.quit);
    h.app.session.finish().await.expect("finish");
}

#[tokio::test(flavor = "multi_thread")]
async fn tui_against_servers() {
    for s in servers() {
        check(&s).await;
    }
}

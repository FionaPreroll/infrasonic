// SPDX-License-Identifier: GPL-3.0-only
//! Soak test: for a long time, random actions of the player against Navidrome and gonic, the window drawn after each.
//! Runs only when `INFRASONIC_SOAK_SECS` is set (and servers are available):
//!
//! `INFRASONIC_SOAK_SECS=600 scripts/e2e-servers.sh cargo test --release -p infrasonic soak -- --nocapture`

use std::time::Duration;

use infrasonic_core::Config;
use infrasonic_core::engine::{Command, PlayState};
use slint::{ComponentHandle, Model, Rgb8Pixel};

use super::{Fixture, e2e_servers, start};
use crate::ui::{AlbumList, Library, Panel, Queue, View};

#[test]
fn soak_random_actions() {
    use infrasonic_e2e::soak::{Growth, Rng};
    let Some((secs, seed)) = infrasonic_e2e::soak::from_env() else {
        return;
    };
    let servers = e2e_servers();
    if servers.is_empty() {
        return;
    }
    start(
        // Faster than real time, so that many songs start, preload and end.
        8.0,
        false,
        |_, _| {
            let mut config = Config::default();
            config.playback.scrobble = false;
            config.playback.sync_queue = false;
            for (name, url) in &servers {
                config.profiles.insert(
                    name.clone(),
                    infrasonic_core::Profile {
                        url: url.clone(),
                        username: "admin".into(),
                        password: Some("admin".into()),
                        ..Default::default()
                    },
                );
            }
            config
        },
        |fx| {
            let Fixture { screen, ui, .. } = fx;
            let lib = ui.global::<Library>();
            for (name, _) in &servers {
                screen.desktop.borrow_mut().start(Some(name.clone()));
                screen.settle(1280, 800);
                assert!(lib.get_server() && !lib.get_problem(), "{name}: connected");
                let mut rng = Rng::new(seed);
                let mut growth = Growth::new(secs);
                let deadline = std::time::Instant::now() + Duration::from_secs(secs);
                let (mut actions, mut started) = (0u64, 0u64);
                let mut last_progress = std::time::Instant::now();
                let mut last_position = (0u64, 0.0f64);
                while std::time::Instant::now() < deadline {
                    // Time passes, the window draws and follows the engine and the threads, as its timer has it do.
                    for _ in 0..1 + rng.below(6) {
                        screen
                            .clock
                            .set(screen.clock.get() + Duration::from_millis(50));
                        slint::platform::update_timers_and_animations();
                        screen.window.request_redraw();
                        screen.window.draw_if_needed(|r| {
                            let mut pixels = vec![Rgb8Pixel::default(); 1280 * 800];
                            r.render(&mut pixels, 1280);
                        });
                        while let Ok(msg) = screen.from.try_recv() {
                            screen.desktop.borrow_mut().handle(msg);
                        }
                        screen.desktop.borrow_mut().tick();
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    let snap = screen.desktop.borrow().snapshot();
                    if let Some(i) = snap.current_index {
                        assert!(
                            i < snap.queue.len(),
                            "{name}: index {i} of {} (seed {seed})",
                            snap.queue.len()
                        );
                    }
                    let uid = snap.current.as_ref().map(|c| c.uid).unwrap_or(0);
                    if uid != last_position.0 && uid != 0 {
                        started += 1;
                    }
                    if snap.state != PlayState::Playing || (uid, snap.position) != last_position {
                        last_progress = std::time::Instant::now();
                    }
                    last_position = (uid, snap.position);
                    assert!(
                        last_progress.elapsed() < Duration::from_secs(15),
                        "{name}: playing but stuck at {last_position:?} (seed {seed})"
                    );
                    let first_album = || {
                        lib.get_album_rows()
                            .row_data(0)
                            .and_then(|line| line.cards.row_data(0))
                            .map(|card| card.id.to_string())
                    };
                    let mut d = screen.desktop.borrow_mut();
                    match rng.below(100) {
                        0..=9 => d.show_list(
                            [AlbumList::All, AlbumList::Random, AlbumList::Recent][rng.below(3)],
                        ),
                        10..=14 => d.show_songs(),
                        15..=18 => d.show_artists(),
                        19..=21 => d.show_genres(),
                        22..=24 => d.show_playlists(),
                        25..=32 => {
                            if let Some(id) = first_album() {
                                d.open(&id);
                            }
                        }
                        33..=40 => {
                            if let Some(id) = first_album() {
                                d.play_album(&id);
                            }
                        }
                        41..=45 if lib.get_view() == View::Songs => d.play_songs(rng.below(9)),
                        46..=57 => d.send(Command::Next),
                        58..=62 => d.send(Command::Previous),
                        63..=70 => d.send(Command::TogglePause),
                        71..=76 => d.send(Command::SeekBy(rng.unit() * 6.0 - 3.0)),
                        77..=80 => d.send(Command::Shuffle),
                        81..=83 => lib.set_view(View::Settings),
                        84..=86 => ui
                            .global::<Queue>()
                            .set_panel([Panel::Queue, Panel::Lyrics, Panel::Closed][rng.below(3)]),
                        87..=89 => d.set_crossfade(rng.below(3)),
                        _ => {}
                    }
                    drop(d);
                    if snap.queue.is_empty()
                        && rng.below(3) == 0
                        && let Some(id) = first_album()
                    {
                        screen.desktop.borrow_mut().play_album(&id);
                    }
                    actions += 1;
                    growth.sample();
                }
                screen.desktop.borrow().send(Command::Stop);
                eprintln!(
                    "{name}: {secs}s seed {seed}: {actions} actions, {started} songs started"
                );
                assert!(started > 10, "{name}: too little playback");
                growth.check(name, 128 * 1024);
            }
        },
    );
}

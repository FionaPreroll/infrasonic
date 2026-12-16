// SPDX-License-Identifier: GPL-3.0-only
//! Soak test of the terminal player: for a long time, random keys against Navidrome and gonic, the screen drawn
//! after each. Runs only when `INFRASONIC_SOAK_SECS` is set (and servers are available):
//!
//! ```sh
//! INFRASONIC_SOAK_SECS=600 scripts/e2e-servers.sh cargo test --release -p infrasonic-tui --test soak -- --nocapture
//! ```
//!
//! Checks: nothing panics, the queue and the song playing agree, playback moves on, memory and threads stay flat.

mod common;

use std::time::{Duration, Instant};

use common::{Harness, local_folders};
use crossterm::event::KeyCode;
use infrasonic_core::config::Playback;
use infrasonic_core::{Config, Session};
use infrasonic_e2e::soak::{Growth, Rng};
use infrasonic_e2e::{Server, null_output, servers};
use infrasonic_engine::PlayState;

/// The keys pressed, with how often: moving about, playing and the queue. None that quits, deletes, asks for
/// text or leaves for another program.
const KEYS: &[(KeyCode, usize)] = &[
    (KeyCode::Down, 12),
    (KeyCode::Up, 6),
    (KeyCode::Enter, 10),
    (KeyCode::Esc, 4),
    (KeyCode::Tab, 3),
    (KeyCode::PageDown, 2),
    (KeyCode::Home, 1),
    (KeyCode::End, 1),
    (KeyCode::Char('1'), 2),
    (KeyCode::Char('2'), 2),
    (KeyCode::Char('3'), 2),
    (KeyCode::Char('4'), 1),
    (KeyCode::Char('5'), 1),
    (KeyCode::Char('6'), 1),
    (KeyCode::Char('7'), 1),
    (KeyCode::Char('['), 1),
    (KeyCode::Char(']'), 1),
    (KeyCode::Char(' '), 6),
    (KeyCode::Char('<'), 3),
    (KeyCode::Char('>'), 6),
    (KeyCode::Char(','), 3),
    (KeyCode::Char('.'), 3),
    (KeyCode::Char('-'), 1),
    (KeyCode::Char('='), 1),
    (KeyCode::Char('a'), 4),
    (KeyCode::Char('i'), 2),
    (KeyCode::Char('r'), 2),
    (KeyCode::Char('w'), 3),
    (KeyCode::Char('L'), 1),
    (KeyCode::Char('E'), 1),
];

fn key(rng: &mut Rng) -> KeyCode {
    let total: usize = KEYS.iter().map(|(_, n)| n).sum();
    let mut at = rng.below(total);
    for (k, n) in KEYS {
        if at < *n {
            return *k;
        }
        at -= n;
    }
    KeyCode::Down
}

async fn soak(server: &Server, secs: u64, seed: u64) {
    let playback = Playback {
        sync_queue: false,
        scrobble: false,
        ..Playback::default()
    };
    let session = Session::connect(
        &server.name,
        &server.profile(),
        playback.clone(),
        null_output(8.0),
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
    // Something to play from the start.
    h.key(KeyCode::Char('r'));

    let mut rng = Rng::new(seed);
    let mut growth = Growth::new(secs);
    let deadline = Instant::now() + Duration::from_secs(secs);
    let (mut keys, mut started) = (0u64, 0u64);
    let mut last_progress = Instant::now();
    let mut last_position = (0u64, 0.0f64);
    while Instant::now() < deadline {
        h.run_for(Duration::from_millis(20 + rng.below(300) as u64))
            .await;
        h.screen();
        let snap = &h.app.snap;
        if let Some(i) = snap.current_index {
            assert!(
                i < snap.queue.len(),
                "{}: index {i} of {} (seed {seed})",
                server.name,
                snap.queue.len()
            );
        }
        let uid = snap.current.as_ref().map(|c| c.uid).unwrap_or(0);
        if uid != last_position.0 && uid != 0 {
            started += 1;
        }
        if snap.state != PlayState::Playing || (uid, snap.position) != last_position {
            last_progress = Instant::now();
        }
        last_position = (uid, snap.position);
        assert!(
            last_progress.elapsed() < Duration::from_secs(15),
            "{}: playing but stuck at {last_position:?} (seed {seed})",
            server.name
        );
        let k = key(&mut rng);
        h.key(k);
        keys += 1;
        if h.app.snap.queue.is_empty() && rng.below(5) == 0 {
            h.key(KeyCode::Char('r'));
        }
        growth.sample();
    }
    eprintln!(
        "{}: {secs}s seed {seed}: {keys} keys, {started} songs started",
        server.name
    );
    assert!(started > 10, "{}: too little playback", server.name);
    growth.check(&server.name, 64 * 1024);
}

#[tokio::test(flavor = "multi_thread")]
async fn soak_random_keys() {
    let Some((secs, seed)) = infrasonic_e2e::soak::from_env() else {
        return;
    };
    for s in servers() {
        soak(&s, secs, seed).await;
    }
}

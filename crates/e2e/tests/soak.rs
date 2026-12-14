// SPDX-License-Identifier: GPL-3.0-only
//! Soak test: random commands against a playing session for a long time.
//!
//! Runs only when `INFRASONIC_SOAK_SECS` is set (and servers are available):
//!
//! ```sh
//! INFRASONIC_SOAK_SECS=1800 scripts/e2e-servers.sh cargo test --release -p infrasonic-e2e --test soak -- --nocapture
//! ```
//!
//! `INFRASONIC_SOAK_SEED` makes a run reproducible. Checks: no errors, consistent snapshots,
//! the engine keeps answering, positions stay in range, playback makes progress, and memory and
//! thread counts stay flat.

use std::time::{Duration, Instant};

use infrasonic_core::settings::Playback;
use infrasonic_core::{Session, SessionEvent};
use infrasonic_e2e::soak::{Growth, Rng};
use infrasonic_e2e::{Server, null_output, servers};
use infrasonic_engine::{Command, Event, PlayState, RepeatMode};
use infrasonic_subsonic::Child;

#[derive(Debug, Default)]
struct Stats {
    commands: u64,
    tracks_started: u64,
    queue_ends: u64,
    max_snapshot_ms: u128,
}

fn random_command(rng: &mut Rng, songs: &[Child], queue_len: usize) -> Option<Command> {
    let track = |c: &Child| infrasonic_core::track_from_child(c);
    let pick = |rng: &mut Rng, max: usize| -> Vec<_> {
        let n = 1 + rng.below(max);
        (0..n)
            .map(|_| track(&songs[rng.below(songs.len())]))
            .collect()
    };
    Some(match rng.below(100) {
        0..=14 => Command::Next,
        15..=21 => Command::Previous,
        22..=31 => Command::SeekBy(rng.unit() * 6.0 - 3.0),
        32..=36 => Command::Seek(rng.unit() * 6.0),
        37..=44 => Command::TogglePause,
        45..=47 => Command::Pause,
        48..=55 => Command::Play,
        56..=61 => Command::Append(pick(rng, 4)),
        62..=65 => Command::InsertNext(pick(rng, 3)),
        66..=70 if queue_len > 0 => Command::Remove(rng.below(queue_len)),
        71..=75 if queue_len > 1 => Command::Move {
            from: rng.below(queue_len),
            to: rng.below(queue_len),
        },
        76..=78 => Command::Shuffle,
        79..=81 => Command::SetRepeat(match rng.below(3) {
            0 => RepeatMode::Off,
            1 => RepeatMode::All,
            _ => RepeatMode::One,
        }),
        82..=86 => Command::SetQueue {
            tracks: pick(rng, 12),
            start: rng.below(4),
            position: rng.unit() * 2.0,
            play: rng.below(4) != 0,
        },
        87..=91 if queue_len > 0 => Command::PlayIndex(rng.below(queue_len)),
        92..=94 => Command::SetVolume(rng.below(101) as u8),
        95 => Command::Stop,
        96 => Command::Clear,
        _ => return None,
    })
}

async fn soak(server: &Server, secs: u64, seed: u64) {
    let playback = Playback {
        sync_queue: false,
        scrobble: false,
        ..Playback::default()
    };
    // Faster than real time so that many track changes, preloads and gapless transitions happen.
    let (session, mut rx) =
        Session::connect(&server.name, &server.profile(), playback, null_output(8.0))
            .await
            .expect("connect");
    let songs = session
        .client()
        .get_random_songs(100, None)
        .await
        .expect("songs");
    assert!(!songs.is_empty());
    session.play_songs(&songs, 0);

    let mut rng = Rng::new(seed);
    let mut stats = Stats::default();
    let deadline = Instant::now() + Duration::from_secs(secs);
    let mut growth = Growth::new(secs);
    let mut last_progress = Instant::now();
    let mut last_position = (0u64, 0.0f64);
    let mut errors = Vec::new();

    while Instant::now() < deadline {
        let wait = Duration::from_millis(20 + rng.below(400) as u64);
        let until = Instant::now() + wait;
        while let Ok(Some(ev)) = tokio::time::timeout_at(until.into(), rx.recv()).await {
            match ev {
                SessionEvent::Engine(Event::Error(e)) | SessionEvent::Error(e) => errors.push(e),
                SessionEvent::Engine(Event::TrackChanged(Some(_))) => stats.tracks_started += 1,
                SessionEvent::Engine(Event::QueueEnded) => stats.queue_ends += 1,
                SessionEvent::Engine(Event::Position { position, duration }) => {
                    assert!(position >= 0.0, "{}: negative position", server.name);
                    if let Some(d) = duration {
                        assert!(position <= d + 0.5, "{}: {position} > {d}", server.name);
                    }
                }
                _ => {}
            }
        }

        let t = Instant::now();
        let snap = session.snapshot();
        stats.max_snapshot_ms = stats.max_snapshot_ms.max(t.elapsed().as_millis());
        if let Some(i) = snap.current_index {
            assert!(
                i < snap.queue.len(),
                "{}: index {i} of {}",
                server.name,
                snap.queue.len()
            );
            assert_eq!(
                snap.current.as_ref().map(|c| c.uid),
                Some(snap.queue[i].uid)
            );
        }
        // Playback must move forward whenever it claims to play.
        let uid = snap.current.as_ref().map(|c| c.uid).unwrap_or(0);
        if snap.state != PlayState::Playing || (uid, snap.position) != last_position {
            last_progress = Instant::now();
            last_position = (uid, snap.position);
        }
        assert!(
            last_progress.elapsed() < Duration::from_secs(15),
            "{}: playing but stuck at {:?} (seed {seed})",
            server.name,
            last_position
        );

        if let Some(cmd) = random_command(&mut rng, &songs, snap.queue.len()) {
            stats.commands += 1;
            session.send(cmd);
        }
        if snap.queue.is_empty() || snap.state == PlayState::Stopped && rng.below(10) == 0 {
            session.play_songs(&songs, rng.below(songs.len()));
        }

        growth.sample();
    }

    session.send(Command::Stop);
    tokio::time::sleep(Duration::from_millis(500)).await;
    eprintln!("{}: {secs}s seed {seed}: {stats:?}", server.name);
    assert!(
        errors.is_empty(),
        "{}: errors (seed {seed}): {errors:#?}",
        server.name
    );
    assert!(
        stats.tracks_started > 10,
        "{}: too little playback: {stats:?}",
        server.name
    );
    assert!(
        stats.max_snapshot_ms < 500,
        "{}: engine slow to answer: {stats:?}",
        server.name
    );
    growth.check(&server.name, 64 * 1024);
    session.shutdown().await.expect("shutdown");
}

#[tokio::test(flavor = "multi_thread")]
async fn soak_random_commands() {
    let Some((secs, seed)) = infrasonic_e2e::soak::from_env() else {
        return;
    };
    for s in servers() {
        soak(&s, secs, seed).await;
    }
}

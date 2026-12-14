// SPDX-License-Identifier: GPL-3.0-only
//! Soak test of the Kotlin interface: for a long time, the calls the Android app makes, in random order, against
//! Navidrome and gonic. Runs only when `INFRASONIC_SOAK_SECS` is set (and servers are available):
//!
//! ```sh
//! INFRASONIC_SOAK_SECS=600 scripts/e2e-servers.sh cargo test --release -p infrasonic-ffi --test soak -- --nocapture
//! ```
//!
//! Checks: no errors, a consistent state, the player keeps answering and playing, memory and threads stay flat.

use std::sync::Arc;
use std::time::{Duration, Instant};

use infrasonic_core::settings::ReplayGainSetting;
use infrasonic_e2e::soak::{Growth, Rng};
use infrasonic_e2e::{Server, servers};
use infrasonic_ffi::*;
use parking_lot::Mutex;

mod common;
use common::block;

/// What the player told, as the app hears it.
#[derive(Debug, Default)]
struct Heard {
    errors: Vec<String>,
    tracks: u64,
    bad_positions: Vec<(f64, Option<f64>)>,
}

#[derive(Default)]
struct Listener(Mutex<Heard>);

impl PlayerListener for Listener {
    fn on_event(&self, event: PlayerEvent) {
        let mut h = self.0.lock();
        match event {
            PlayerEvent::Error { message } => h.errors.push(message),
            PlayerEvent::TrackChanged { item: Some(_) } => h.tracks += 1,
            PlayerEvent::Position { position, duration }
                if position < 0.0 || duration.is_some_and(|d| position > d + 0.5) =>
            {
                h.bad_positions.push((position, duration));
            }
            _ => {}
        }
    }
}

/// One of the calls the app makes, as often as it makes them.
fn step(app: &Infrasonic, rng: &mut Rng, songs: &[Song], queue: u32) {
    let pick = |rng: &mut Rng, max: usize| -> Vec<Song> {
        (0..1 + rng.below(max))
            .map(|_| songs[rng.below(songs.len())].clone())
            .collect()
    };
    let index = |rng: &mut Rng| rng.below(queue as usize) as u32;
    let command = match rng.below(100) {
        0..=14 => PlayerCommand::Next,
        15..=20 => PlayerCommand::Previous,
        21..=29 => PlayerCommand::SeekBy {
            seconds: rng.unit() * 6.0 - 3.0,
        },
        30..=34 => PlayerCommand::Seek {
            seconds: rng.unit() * 6.0,
        },
        35..=42 => PlayerCommand::TogglePause,
        43..=48 => PlayerCommand::Play,
        49..=52 if queue > 0 => PlayerCommand::Remove { index: index(rng) },
        53..=56 if queue > 1 => PlayerCommand::Move {
            from: index(rng),
            to: index(rng),
        },
        57..=60 if queue > 0 => PlayerCommand::PlayIndex { index: index(rng) },
        61..=62 => PlayerCommand::Shuffle,
        63..=64 => PlayerCommand::SetRepeat {
            repeat: [Repeat::Off, Repeat::All, Repeat::One][rng.below(3)],
        },
        65..=66 => PlayerCommand::SetVolume {
            volume: rng.below(101) as u8,
        },
        67 => PlayerCommand::Stop,
        68 => PlayerCommand::Clear,
        69..=72 => return app.enqueue(pick(rng, 4)).expect("enqueue"),
        73..=74 => return app.enqueue_next(pick(rng, 3)).expect("enqueue next"),
        75..=78 => {
            let songs = pick(rng, 12);
            let start = rng.below(songs.len()) as u32;
            return app.play(songs, start).expect("play");
        }
        79..=80 => return app.set_speed(0.5 + rng.unit() as f32 * 1.5),
        81..=82 => {
            let eq = (rng.below(2) == 0).then(|| EqualizerSettings {
                preamp_db: -3.0,
                gains_db: (0..10).map(|_| rng.unit() as f32 * 12.0 - 6.0).collect(),
            });
            return app.set_equalizer(eq);
        }
        83..=84 => {
            let mut s = app.settings();
            s.playback.crossfade_secs = [0.0, 2.0, 5.0][rng.below(3)];
            s.playback.replay_gain = [
                ReplayGainSetting::Off,
                ReplayGainSetting::Track,
                ReplayGainSetting::Album,
            ][rng.below(3)];
            return app.set_settings(s);
        }
        85..=86 => return app.save_local_queue().expect("save the queue"),
        // Browsing while it plays, as the app does.
        87..=89 => {
            block(app.album_list(AlbumListKind::Random, 20, 0)).expect("albums");
            return;
        }
        90..=91 => {
            block(app.search("song".into(), 20, 0)).expect("search");
            return;
        }
        92..=93 => {
            let id = songs[rng.below(songs.len())].album_id.clone();
            if let Some(id) = id {
                block(app.album(id)).expect("album");
            }
            return;
        }
        94 => {
            block(app.artists()).expect("artists");
            return;
        }
        _ => return,
    };
    app.command(command).expect("command");
}

fn soak(server: &Server, secs: u64, seed: u64) {
    let dir = tempfile::tempdir().expect("tmp");
    // Faster than real time, so that many songs start, preload and end.
    let app = Infrasonic::with_null_output(
        dir.path().join("data").to_string_lossy().into(),
        dir.path().join("cache").to_string_lossy().into(),
        8.0,
    )
    .expect("app");
    let mut settings = app.settings();
    settings.playback.scrobble = false;
    settings.playback.sync_queue = false;
    app.set_settings(settings);
    let heard = Arc::new(Listener::default());
    app.set_listener(Some(Arc::clone(&heard) as Arc<dyn PlayerListener>));
    let profile = ServerProfile {
        id: "soak".into(),
        name: server.name.clone(),
        url: server.url.clone(),
        auth: token_auth("admin".into(), "admin".into()),
        allow_self_signed: false,
        pinned_certificate: None,
    };
    block(app.connect(profile)).expect("connect");
    let songs = block(app.random_songs(100, None)).expect("songs");
    assert!(!songs.is_empty());
    app.play(songs.clone(), 0).expect("play");

    let mut rng = Rng::new(seed);
    let mut growth = Growth::new(secs);
    let deadline = Instant::now() + Duration::from_secs(secs);
    let mut steps = 0u64;
    let mut slowest = Duration::ZERO;
    let mut last_progress = Instant::now();
    let mut last_position = (String::new(), 0.0);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20 + rng.below(400) as u64));
        let t = Instant::now();
        let state = app.state().expect("connected");
        slowest = slowest.max(t.elapsed());
        if let Some(i) = state.index {
            assert!(
                i < state.queue_length,
                "{}: index {i} of {} (seed {seed})",
                server.name,
                state.queue_length
            );
        }
        // Playback must move forward whenever it claims to play.
        let id = state
            .current
            .as_ref()
            .map(|c| c.song.id.clone())
            .unwrap_or_default();
        if state.state != PlayState::Playing || (id.clone(), state.position) != last_position {
            last_progress = Instant::now();
            last_position = (id, state.position);
        }
        assert!(
            last_progress.elapsed() < Duration::from_secs(15),
            "{}: playing but stuck at {last_position:?} (seed {seed})",
            server.name
        );
        step(&app, &mut rng, &songs, state.queue_length);
        if state.queue_length == 0 || state.state == PlayState::Stopped && rng.below(10) == 0 {
            app.play(songs.clone(), rng.below(songs.len()) as u32)
                .expect("play");
        }
        steps += 1;
        growth.sample();
    }

    app.command(PlayerCommand::Stop).expect("stop");
    std::thread::sleep(Duration::from_millis(500));
    let heard = std::mem::take(&mut *heard.0.lock());
    eprintln!(
        "{}: {secs}s seed {seed}: {steps} steps, {} songs started, slowest state {slowest:?}",
        server.name, heard.tracks
    );
    assert!(
        heard.errors.is_empty(),
        "{}: errors (seed {seed}): {:#?}",
        server.name,
        heard.errors
    );
    assert!(
        heard.bad_positions.is_empty(),
        "{}: positions out of range (seed {seed}): {:?}",
        server.name,
        heard.bad_positions
    );
    assert!(
        heard.tracks > 10,
        "{}: too little playback: {} songs",
        server.name,
        heard.tracks
    );
    assert!(
        slowest < Duration::from_millis(500),
        "{}: slow to answer: {slowest:?}",
        server.name
    );
    growth.check(&server.name, 64 * 1024);
    app.disconnect();
}

#[test]
fn soak_the_apps_calls() {
    let Some((secs, seed)) = infrasonic_e2e::soak::from_env() else {
        return;
    };
    for s in servers() {
        soak(&s, secs, seed);
    }
}

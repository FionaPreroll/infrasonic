// SPDX-License-Identifier: GPL-3.0-only
//! A paired TV that lies: what it sends a phone stays within the limits on the phone, and a
//! flood of messages does not pile up there.

use std::time::Duration;

use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

use crate::identity::Identity;
use crate::wire::{
    self, Answer, Hello, Message, QueueEntry, Secret, Snapshot, State, Track, Wire as _,
};
use crate::*;

/// A TV with a key of its own that speaks the protocol as it likes, and the phone's record of it.
struct LyingTv {
    listener: TcpListener,
    acceptor: TlsAcceptor,
    paired: PairedTv,
    _dir: tempfile::TempDir,
}

impl LyingTv {
    async fn start() -> Self {
        let dir = tempfile::tempdir().expect("dir");
        let identity = Identity::load_or_create(&dir.path().join("tv.key")).expect("key");
        let acceptor = TlsAcceptor::from(tls::server_config(&identity).expect("config"));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let paired = PairedTv {
            id: identity.id().to_string(),
            name: "Living room".into(),
            phone: "ab".repeat(16),
            token: Secret("cd".repeat(32)),
        };
        Self {
            listener,
            acceptor,
            paired,
            _dir: dir,
        }
    }

    /// The phone's connection: its hello read, `state` sent as the welcome.
    async fn accept(&self, state: State) -> TlsStream<TcpStream> {
        self.accept_as(VERSIONS.newest, state).await.0
    }

    /// The same as a TV of protocol `version`; also the phone's hello.
    async fn accept_as(&self, version: u32, state: State) -> (TlsStream<TcpStream>, Hello) {
        let (tcp, _) = self.listener.accept().await.expect("accept");
        let mut tls = self.acceptor.accept(tcp).await.expect("tls");
        let hello: Hello = wire::read_message(&mut tls, limits::FRAME_BEFORE_AUTH)
            .await
            .expect("hello");
        let welcome = Answer::Welcome {
            version,
            tv: "Living room".into(),
            state,
        };
        wire::write(&mut tls, &welcome.encode().expect("encode"))
            .await
            .expect("welcome");
        (tls, hello)
    }
}

/// What a lying TV puts into the texts a phone shows: a terminal's title, a name turned around.
const HOSTILE: &str = "\u{1b}]0;x\u{7}\u{202e}";

fn entry(uid: u64, text: &str) -> QueueEntry {
    let shown = format!("{HOSTILE}{text}");
    let track = Track {
        id: text.into(),
        title: shown.clone(),
        artist: shown.clone(),
        album: shown,
        cover_art: Some(text.into()),
        ..Track::default()
    };
    QueueEntry { uid, track }
}

/// A state far beyond what a TV makes: more songs than a queue holds, long texts, a current
/// song past the end.
fn huge_state() -> State {
    let long = "x".repeat(1000);
    let queue: Vec<QueueEntry> = (0..limits::QUEUE as u64 + 2000)
        .map(|i| entry(i, if i < 10 { &long } else { "s" }))
        .collect();
    State {
        snapshot: Snapshot {
            current: Some(entry(0, &long)),
            current_index: Some(1_000_000),
            queue,
            ..Snapshot::default()
        },
        visualizer: VisualizerState {
            preset: Some(long.clone()),
            held: false,
        },
        server: Some(format!("{HOSTILE}{long}")),
        equalizer: None,
    }
}

fn within_limits(state: &TvState) {
    let s = &state.snapshot;
    assert!(s.queue.len() <= limits::QUEUE, "{} songs", s.queue.len());
    assert!(
        s.current_index.is_none_or(|i| i < s.queue.len()),
        "current song {:?} of {}",
        s.current_index,
        s.queue.len()
    );
    for t in s.queue.iter().chain(&s.current).map(|e| &e.track) {
        assert!(t.id.len() <= limits::ID_LEN, "id of {} bytes", t.id.len());
        for text in [&t.title, &t.artist, &t.album] {
            assert!(
                text.chars().count() <= limits::FIELD,
                "{} characters",
                text.len()
            );
            assert!(!text.contains(infrasonic_text::is_hidden), "{text:?}");
        }
        let cover = t.cover_art.as_deref().unwrap_or_default();
        assert!(
            cover.len() <= limits::ID_LEN,
            "cover id of {} bytes",
            cover.len()
        );
    }
    let preset = state.visualizer.preset.as_deref().unwrap_or_default();
    assert!(
        preset.len() <= limits::ID_LEN,
        "preset of {} bytes",
        preset.len()
    );
    let server = state.server.as_deref().unwrap_or_default();
    assert!(
        server.chars().count() <= limits::NAME,
        "server of {} characters",
        server.len()
    );
    assert!(!server.contains(infrasonic_text::is_hidden), "{server:?}");
}

#[tokio::test]
async fn a_lying_tvs_state_is_cut_to_the_limits() {
    let tv = LyingTv::start().await;
    let addr = tv.listener.local_addr().expect("addr");
    let (phone, tv_side) = tokio::join!(connect(addr, &tv.paired), tv.accept(huge_state()));
    let (connection, mut updates) = phone.expect("connect");
    let mut tv_side = tv_side;
    within_limits(&connection.state());

    // Later messages: a whole state again, an event whose status lies, a long problem.
    for m in [
        Message::State {
            state: huge_state(),
        },
        Message::Event {
            event: wire::Event::QueueChanged,
            status: huge_state().snapshot,
        },
        Message::Visualizer {
            state: huge_state().visualizer,
        },
        Message::Problem {
            message: format!("{HOSTILE}{}", "p".repeat(100_000)),
        },
        Message::Event {
            event: wire::Event::Error(format!("{HOSTILE}{}", "e".repeat(100_000))),
            status: huge_state().snapshot,
        },
        Message::Event {
            event: wire::Event::Unplayable {
                track: entry(1, &"u".repeat(1000)).track,
                damaged: false,
            },
            status: huge_state().snapshot,
        },
    ] {
        wire::write(&mut tv_side, &m.encode().expect("encode"))
            .await
            .expect("send");
        let update = tokio::time::timeout(Duration::from_secs(10), updates.recv())
            .await
            .expect("in time")
            .expect("an update");
        within_limits(&connection.state());
        match update {
            Update::Problem(p) => {
                assert!(p.chars().count() <= limits::FIELD, "{} bytes", p.len());
                assert!(!p.contains(infrasonic_text::is_hidden), "{p:?}");
            }
            Update::Visualizer(v) => {
                assert!(v.preset.unwrap_or_default().len() <= limits::ID_LEN)
            }
            Update::Event(infrasonic_engine::Event::Error(e)) => {
                assert!(
                    e.chars().count() <= limits::FIELD,
                    "error of {} bytes",
                    e.len()
                );
                assert!(!e.contains(infrasonic_text::is_hidden), "{e:?}");
            }
            Update::Event(infrasonic_engine::Event::Unplayable { track, .. }) => {
                let mut state = TvState::default();
                state.snapshot.current = Some(infrasonic_engine::QueueEntry { uid: 1, track });
                within_limits(&state);
            }
            Update::Closed(reason) => panic!("the phone hung up: {reason:?}"),
            _ => {}
        }
    }

    // A resume point is the TV's own business, and an event of a newer TV unknown here: the
    // phone passes neither on, and no text of theirs.
    for event in [
        format!(
            r#"{{"ResumePoint":{{"id":"{}","position":1.0}}}}"#,
            "r".repeat(100_000)
        ),
        format!(r#"{{"Confetti":"{}"}}"#, "c".repeat(100_000)),
    ] {
        let status = serde_json::to_string(&Snapshot::default()).expect("json");
        let json = format!(r#"{{"type":"event","event":{event},"status":{status}}}"#);
        let mut frame = (json.len() as u32).to_be_bytes().to_vec();
        frame.extend(json.as_bytes());
        wire::write(&mut tv_side, &frame).await.expect("send");
    }
    let problem = Message::Problem {
        message: "after".into(),
    };
    wire::write(&mut tv_side, &problem.encode().expect("encode"))
        .await
        .expect("send");
    let next = tokio::time::timeout(Duration::from_secs(10), updates.recv())
        .await
        .expect("in time")
        .expect("an update");
    assert!(
        matches!(&next, Update::Problem(p) if p == "after"),
        "the phone passed on {next:?}"
    );
    assert!(connection.is_open());
}

#[tokio::test]
async fn a_flood_from_a_tv_does_not_pile_up_on_the_phone() {
    let tv = LyingTv::start().await;
    let addr = tv.listener.local_addr().expect("addr");
    let (phone, tv_side) = tokio::join!(connect(addr, &tv.paired), tv.accept(State::default()));
    let (connection, updates) = phone.expect("connect");
    let mut tv_side = tv_side;
    // Nobody reads the updates on the phone (its app is busy); the TV sends as fast as it can.
    // 200 000 frames of 200 bytes are far more than the sockets' buffers hold, so the TV's
    // writes have to stall once the phone stops reading.
    const FRAMES: usize = 200_000;
    let frame = Message::Visualizer {
        state: VisualizerState {
            preset: Some("p".repeat(200)),
            held: false,
        },
    }
    .encode()
    .expect("encode");
    let sent = std::sync::atomic::AtomicUsize::new(0);
    let flood = tokio::time::timeout(Duration::from_secs(5), async {
        while sent.load(std::sync::atomic::Ordering::Relaxed) < FRAMES {
            wire::write(&mut tv_side, &frame).await.expect("send");
            sent.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    })
    .await;
    let sent = sent.into_inner();
    assert!(
        flood.is_err(),
        "the phone took all {sent} frames while nobody read its updates"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        updates.len() <= limits::UPDATES,
        "{} updates wait on the phone ({sent} sent)",
        updates.len()
    );
    assert!(connection.is_open());
}

#[tokio::test]
async fn a_phone_talks_to_a_tv_of_version_1_and_not_to_a_newer_one_it_does_not_speak() {
    let tv = LyingTv::start().await;
    let addr = tv.listener.local_addr().expect("addr");
    let (phone, tv_side) =
        tokio::join!(connect(addr, &tv.paired), tv.accept_as(1, State::default()));
    let (connection, mut updates) = phone.expect("connect");
    let (mut tv_side, hello) = tv_side;
    // A TV of version 1 sees `version` 1, which is all it checks.
    assert!(
        matches!(hello, Hello::Hello { version: 1, .. }),
        "{hello:?}"
    );
    // What it sends, as its engine wrote it.
    let event = r#"{"type":"event","event":{"VolumeChanged":30},"status":{"state":"Paused","current":null,"current_index":null,"position":0.0,"duration":null,"volume":30,"repeat":"Off","queue":[],"underruns":0,"replay_gain_db":null}}"#;
    let mut frame = (event.len() as u32).to_be_bytes().to_vec();
    frame.extend(event.as_bytes());
    wire::write(&mut tv_side, &frame).await.expect("send");
    let update = tokio::time::timeout(Duration::from_secs(10), updates.recv())
        .await
        .expect("in time")
        .expect("an update");
    assert_eq!(
        update,
        Update::Event(infrasonic_engine::Event::VolumeChanged(30))
    );
    assert_eq!(
        connection.state().snapshot.state,
        infrasonic_engine::PlayState::Paused
    );

    // A TV that speaks only versions after this build's is refused by the phone.
    let (phone, _) = tokio::join!(
        connect(addr, &tv.paired),
        tv.accept_as(VERSIONS.newest + 1, State::default())
    );
    assert!(
        matches!(phone, Err(Error::Refused(wire::Refusal::Version))),
        "{phone:?}"
    );
}

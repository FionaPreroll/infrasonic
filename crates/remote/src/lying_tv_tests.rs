// SPDX-License-Identifier: GPL-3.0-only
//! A paired TV that lies: what it sends a phone stays within the limits on the phone, and a
//! flood of messages does not pile up there.

use std::sync::Arc;
use std::time::Duration;

use infrasonic_engine::{QueueEntry, Snapshot, Track};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

use crate::identity::Identity;
use crate::wire::{self, Answer, Hello, Message, Secret, State, Wire as _};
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
        let (tcp, _) = self.listener.accept().await.expect("accept");
        let mut tls = self.acceptor.accept(tcp).await.expect("tls");
        let _: Hello = wire::read_message(&mut tls, limits::FRAME_BEFORE_AUTH)
            .await
            .expect("hello");
        let welcome = Answer::Welcome {
            version: PROTOCOL_VERSION,
            tv: "Living room".into(),
            state,
        };
        wire::write(&mut tls, &welcome.encode().expect("encode"))
            .await
            .expect("welcome");
        tls
    }
}

fn entry(uid: u64, text: &str) -> QueueEntry {
    let mut track = Track::new(text, text);
    track.artist = text.into();
    track.album = text.into();
    track.cover_art = Some(text.into());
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
            queue: Arc::new(queue),
            ..Snapshot::default()
        },
        visualizer: VisualizerState {
            preset: Some(long.clone()),
            held: false,
        },
        server: Some(long),
        equalizer: None,
    }
}

fn within_limits(state: &State) {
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
            event: infrasonic_engine::Event::QueueChanged,
            status: huge_state().snapshot,
        },
        Message::Visualizer {
            state: huge_state().visualizer,
        },
        Message::Problem {
            message: "p".repeat(100_000),
        },
        Message::Event {
            event: infrasonic_engine::Event::Error("e".repeat(100_000)),
            status: huge_state().snapshot,
        },
        Message::Event {
            event: infrasonic_engine::Event::Unplayable {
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
            Update::Problem(p) => assert!(p.chars().count() <= limits::FIELD, "{} bytes", p.len()),
            Update::Visualizer(v) => {
                assert!(v.preset.unwrap_or_default().len() <= limits::ID_LEN)
            }
            Update::Event(infrasonic_engine::Event::Error(e)) => {
                assert!(
                    e.chars().count() <= limits::FIELD,
                    "error of {} bytes",
                    e.len()
                )
            }
            Update::Event(infrasonic_engine::Event::Unplayable { track, .. }) => {
                let mut state = State::default();
                state.snapshot.current = Some(QueueEntry { uid: 1, track });
                within_limits(&state);
            }
            Update::Closed(reason) => panic!("the phone hung up: {reason:?}"),
            _ => {}
        }
    }

    // A resume point is the TV's own business: the phone passes none on.
    let resume = Message::Event {
        event: infrasonic_engine::Event::ResumePoint {
            id: "r".repeat(100_000),
            position: Some(1.0),
        },
        status: Snapshot::default(),
    };
    wire::write(&mut tv_side, &resume.encode().expect("encode"))
        .await
        .expect("send");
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

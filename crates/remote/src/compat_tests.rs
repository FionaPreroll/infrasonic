// SPDX-License-Identifier: GPL-3.0-only
//! What keeps phones and TVs of different builds talking: the JSON of every event and state as
//! literal text, and the types of protocol version 1 as its builds have them, frozen here.
//!
//! A test here that fails after a change in the engine means the change reached the wire: give
//! it its place in [`crate::wire::playback`] instead. A change of the JSON itself is a change of
//! the protocol (see [`crate::wire`] on versions).

use infrasonic_engine as engine;

use crate::VERSIONS;
use crate::wire::{
    self, Answer, Event, Hello, Message, PlayState, QueueEntry, RepeatMode, Snapshot, State, Track,
    VisualizerState, Wire as _,
};

/// The types of protocol version 1, as the builds from 2026-11-30 to this change have them:
/// the engine's types then, and the messages of `crates/remote/src/wire.rs` then. Only what
/// those builds read, with the same serde attributes.
pub(crate) mod v1 {
    #![allow(dead_code, clippy::enum_variant_names)]
    use serde::Deserialize;

    #[derive(Debug, Deserialize, PartialEq)]
    pub enum PlayState {
        Stopped,
        Buffering,
        Playing,
        Paused,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    pub enum RepeatMode {
        Off,
        All,
        One,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    pub struct ReplayGain {
        pub track_gain: Option<f32>,
        pub track_peak: Option<f32>,
        pub album_gain: Option<f32>,
        pub album_peak: Option<f32>,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    pub struct Track {
        pub id: String,
        pub title: String,
        pub artist: String,
        pub album: String,
        pub duration: Option<f64>,
        pub suffix: Option<String>,
        pub content_type: Option<String>,
        pub cover_art: Option<String>,
        pub track_number: Option<u32>,
        pub disc_number: Option<u32>,
        pub year: Option<i32>,
        pub genre: Option<String>,
        pub bit_rate: Option<u32>,
        pub album_id: Option<String>,
        pub artist_id: Option<String>,
        pub starred: bool,
        pub rating: Option<u8>,
        pub replay_gain: Option<ReplayGain>,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    pub struct QueueEntry {
        pub uid: u64,
        pub track: Track,
    }

    /// Without `Unplayable`, which builds before 2026-12-15 do not know.
    #[derive(Debug, Deserialize, PartialEq)]
    pub enum Event {
        StateChanged(PlayState),
        TrackChanged(Option<QueueEntry>),
        QueueChanged,
        Position {
            position: f64,
            duration: Option<f64>,
        },
        VolumeChanged(u8),
        RepeatChanged(RepeatMode),
        QueueEnded,
        Error(String),
        ResumePoint {
            id: String,
            position: Option<f64>,
        },
    }

    #[derive(Debug, Deserialize, PartialEq)]
    pub struct Snapshot {
        pub state: PlayState,
        pub current: Option<QueueEntry>,
        pub current_index: Option<usize>,
        pub position: f64,
        pub duration: Option<f64>,
        pub volume: u8,
        pub repeat: RepeatMode,
        pub queue: Vec<QueueEntry>,
        pub underruns: u64,
        pub replay_gain_db: Option<f32>,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    pub struct VisualizerState {
        pub preset: Option<String>,
        pub held: bool,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    pub struct State {
        pub snapshot: Snapshot,
        pub visualizer: VisualizerState,
        pub server: Option<String>,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    #[serde(tag = "type", rename_all = "snake_case")]
    pub enum Message {
        Pong,
        Event {
            event: Event,
            status: Snapshot,
        },
        State {
            state: State,
        },
        Visualizer {
            state: VisualizerState,
        },
        Problem {
            message: String,
        },
        #[serde(other)]
        Unknown,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    #[serde(tag = "type", rename_all = "snake_case")]
    pub enum Answer {
        Welcome {
            version: u32,
            tv: String,
            state: State,
        },
        Challenge {
            spake: String,
        },
        Paired {
            mac: String,
            phone: String,
            token: String,
            tv: String,
        },
        Refused {
            reason: String,
        },
    }

    #[derive(Debug, Deserialize, PartialEq)]
    #[serde(tag = "type", rename_all = "snake_case")]
    pub enum Hello {
        Hello {
            version: u32,
            phone: String,
            token: String,
        },
        Pair {
            version: u32,
            name: String,
            spake: String,
        },
        Confirm {
            mac: String,
        },
    }

    /// The frame's message as a phone of version 1 reads it.
    pub fn message(frame: &[u8]) -> Message {
        serde_json::from_slice(&frame[4..]).expect("a phone of version 1 reads it")
    }
}

/// A song with every field set.
fn track() -> Track {
    Track {
        id: "s1".into(),
        title: "Title".into(),
        artist: "Artist".into(),
        album: "Album".into(),
        duration: Some(180.5),
        suffix: Some("flac".into()),
        content_type: Some("audio/flac".into()),
        cover_art: Some("c1".into()),
        track_number: Some(3),
        disc_number: Some(1),
        year: Some(1999),
        genre: Some("Jazz".into()),
        bit_rate: Some(900),
        album_id: Some("al1".into()),
        artist_id: Some("ar1".into()),
        starred: true,
        rating: Some(4),
    }
}

const TRACK: &str = r#"{"id":"s1","title":"Title","artist":"Artist","album":"Album","duration":180.5,"suffix":"flac","content_type":"audio/flac","cover_art":"c1","track_number":3,"disc_number":1,"year":1999,"genre":"Jazz","bit_rate":900,"album_id":"al1","artist_id":"ar1","starred":true,"rating":4}"#;

fn entry() -> QueueEntry {
    QueueEntry {
        uid: 7,
        track: track(),
    }
}

/// A state with every field set.
fn snapshot() -> Snapshot {
    Snapshot {
        state: PlayState::Playing,
        current: Some(entry()),
        current_index: Some(0),
        position: 12.5,
        duration: Some(180.5),
        volume: 80,
        repeat: RepeatMode::All,
        queue: vec![entry()],
        underruns: 2,
        replay_gain_db: Some(-6.5),
    }
}

/// Every event that travels, with its JSON.
fn events() -> Vec<(Event, String)> {
    vec![
        (
            Event::StateChanged(PlayState::Playing),
            r#"{"StateChanged":"Playing"}"#.into(),
        ),
        (
            Event::TrackChanged(Some(entry())),
            format!(r#"{{"TrackChanged":{{"uid":7,"track":{TRACK}}}}}"#),
        ),
        (Event::TrackChanged(None), r#"{"TrackChanged":null}"#.into()),
        (Event::QueueChanged, r#""QueueChanged""#.into()),
        (
            Event::Position {
                position: 1.5,
                duration: Some(3.0),
            },
            r#"{"Position":{"position":1.5,"duration":3.0}}"#.into(),
        ),
        (Event::VolumeChanged(40), r#"{"VolumeChanged":40}"#.into()),
        (
            Event::RepeatChanged(RepeatMode::One),
            r#"{"RepeatChanged":"One"}"#.into(),
        ),
        (Event::QueueEnded, r#""QueueEnded""#.into()),
        (Event::Error("oops".into()), r#"{"Error":"oops"}"#.into()),
        (
            Event::Unplayable {
                track: track(),
                damaged: true,
            },
            format!(r#"{{"Unplayable":{{"track":{TRACK},"damaged":true}}}}"#),
        ),
    ]
}

#[test]
fn every_event_and_value_keeps_its_json() {
    // Every variant is in the list once: a new one has to be added here, with its version.
    for (event, _) in events() {
        match event {
            Event::StateChanged(_)
            | Event::TrackChanged(_)
            | Event::QueueChanged
            | Event::Position { .. }
            | Event::VolumeChanged(_)
            | Event::RepeatChanged(_)
            | Event::QueueEnded
            | Event::Error(_)
            | Event::Unplayable { .. }
            | Event::Unknown(_) => {}
        }
    }
    for (event, json) in events() {
        assert_eq!(serde_json::to_string(&event).expect("json"), json);
        assert_eq!(
            serde_json::from_str::<Event>(&json).expect("read"),
            event,
            "{json}"
        );
    }
    for state in [
        PlayState::Stopped,
        PlayState::Buffering,
        PlayState::Playing,
        PlayState::Paused,
        PlayState::Unknown,
    ] {
        // Every value is in the list: a new one has to be added here.
        let json = match state {
            PlayState::Stopped => "Stopped",
            PlayState::Buffering => "Buffering",
            PlayState::Playing => "Playing",
            PlayState::Paused => "Paused",
            PlayState::Unknown => "Unknown",
        };
        assert_eq!(
            serde_json::to_string(&state).expect("json"),
            format!(r#""{json}""#)
        );
    }
    for repeat in [
        RepeatMode::Off,
        RepeatMode::All,
        RepeatMode::One,
        RepeatMode::Unknown,
    ] {
        let json = match repeat {
            RepeatMode::Off => "Off",
            RepeatMode::All => "All",
            RepeatMode::One => "One",
            RepeatMode::Unknown => "Unknown",
        };
        assert_eq!(
            serde_json::to_string(&repeat).expect("json"),
            format!(r#""{json}""#)
        );
    }
    assert_eq!(
        serde_json::to_string(&snapshot()).expect("json"),
        format!(
            r#"{{"state":"Playing","current":{{"uid":7,"track":{TRACK}}},"current_index":0,"position":12.5,"duration":180.5,"volume":80,"repeat":"All","queue":[{{"uid":7,"track":{TRACK}}}],"underruns":2,"replay_gain_db":-6.5}}"#
        )
    );
}

#[test]
fn the_engine_reaches_the_wire_only_through_its_conversion() {
    // Every field of the engine's track and state has its place (the conversion destructures
    // them without `..`), and comes back the same; ReplayGain stays on the TV.
    let wire = track();
    let mut engine: engine::Track = wire.clone().into();
    assert_eq!(Track::from(&engine), wire);
    engine.replay_gain = Some(engine::ReplayGain {
        track_gain: Some(-3.0),
        ..Default::default()
    });
    assert!(
        !serde_json::to_string(&Track::from(&engine))
            .expect("json")
            .contains("gain")
    );
    let mut engine = snapshot().into_engine(&engine::Snapshot::default());
    assert_eq!(Snapshot::from_engine(&engine, true), snapshot());
    // Events carry no queue.
    assert!(Snapshot::from_engine(&engine, false).queue.is_empty());
    engine.current_index = Some(usize::MAX);
    assert_eq!(Snapshot::from_engine(&engine, true).current_index, None);
    for (event, _) in events() {
        let back = event.clone().into_engine().expect("known");
        assert_eq!(Event::from_engine(&back), Some(event));
    }
    // The TV keeps its resume points.
    let resume = engine::Event::ResumePoint {
        id: "s1".into(),
        position: Some(1.0),
    };
    assert_eq!(Event::from_engine(&resume), None);
}

#[test]
fn what_a_newer_tv_adds_is_skipped_not_an_error() {
    // An event this side does not know, as text or with data.
    for json in [
        r#""Confetti""#,
        r#"{"Confetti":{"colors":3}}"#,
        r#"{"Lyrics":["a","b"]}"#,
    ] {
        let event = serde_json::from_str::<Event>(json).expect(json);
        assert!(matches!(event, Event::Unknown(_)), "{json}: {event:?}");
        assert_eq!(event.into_engine(), None);
    }
    // A state or a repeat mode it does not know, new fields, and missing ones.
    let status = r#"{"state":"Casting","repeat":"Shuffle","volume":50,"lyrics":"la"}"#;
    let message = format!(r#"{{"type":"event","event":"QueueEnded","status":{status}}}"#);
    let Message::Event { event, status } = Message::decode(message.as_bytes()).expect("read")
    else {
        panic!("not an event");
    };
    assert_eq!(event, Event::QueueEnded);
    assert_eq!(status.state, PlayState::Unknown);
    assert_eq!(status.repeat, RepeatMode::Unknown);
    assert_eq!(status.volume, 50);
    assert_eq!(status.queue, Vec::new());
    // The phone keeps what it knew.
    let before = engine::Snapshot {
        state: engine::PlayState::Paused,
        repeat: engine::RepeatMode::One,
        ..Default::default()
    };
    let after = status.into_engine(&before);
    assert_eq!(after.state, engine::PlayState::Paused);
    assert_eq!(after.repeat, engine::RepeatMode::One);
    assert_eq!(after.volume, 50);
    // An unknown event in a state is not one the phone shows.
    assert_eq!(Event::StateChanged(PlayState::Unknown).into_engine(), None);
    // A song with fields missing or added.
    let track: Track =
        serde_json::from_str(r#"{"id":"s","title":"T","mood":"calm"}"#).expect("read");
    assert_eq!(track.title, "T");
    assert!(!track.starred);
    // Repeat in a request of a newer phone: the TV does nothing.
    let request = br#"{"type":"command","command":{"type":"set_repeat","repeat":"Shuffle"}}"#;
    match wire::Request::decode(request).expect("read") {
        wire::Request::Command { command } => assert_eq!(command.into_engine(), None),
        other => panic!("{other:?}"),
    }
}

#[test]
fn what_a_tv_of_version_1_sends_is_read() {
    // Its welcome, as its engine wrote it (with ReplayGain), and its events.
    let v1_track = r#"{"id":"s1","title":"Title","artist":"Artist","album":"Album","duration":180.5,"suffix":"flac","content_type":"audio/flac","cover_art":"c1","track_number":3,"disc_number":1,"year":1999,"genre":"Jazz","bit_rate":900,"album_id":"al1","artist_id":"ar1","starred":true,"rating":4,"replay_gain":{"track_gain":-3.0,"track_peak":0.9,"album_gain":null,"album_peak":null}}"#;
    let v1_snapshot = format!(
        r#"{{"state":"Playing","current":{{"uid":7,"track":{v1_track}}},"current_index":0,"position":12.5,"duration":180.5,"volume":80,"repeat":"All","queue":[{{"uid":7,"track":{v1_track}}}],"underruns":2,"replay_gain_db":-6.5}}"#
    );
    let welcome = format!(
        r#"{{"type":"welcome","version":1,"tv":"Living room","state":{{"snapshot":{v1_snapshot},"visualizer":{{"preset":null,"held":false}},"server":"Home"}}}}"#
    );
    match Answer::decode(welcome.as_bytes()).expect("read") {
        Answer::Welcome { version, state, .. } => {
            assert_eq!(version, 1);
            assert_eq!(state.snapshot, snapshot());
            assert_eq!(state.server.as_deref(), Some("Home"));
        }
        other => panic!("{other:?}"),
    }
    for (event, json) in events() {
        let message = format!(r#"{{"type":"event","event":{json},"status":{v1_snapshot}}}"#);
        assert_eq!(
            Message::decode(message.as_bytes()).expect("read"),
            Message::Event {
                event,
                status: snapshot(),
            },
        );
    }
}

#[test]
fn a_phone_of_version_1_reads_what_a_tv_sends_it() {
    let state = State {
        snapshot: snapshot(),
        visualizer: VisualizerState {
            preset: Some("p".into()),
            held: true,
        },
        server: Some("Home".into()),
        equalizer: None,
    };
    let welcome = Answer::Welcome {
        version: 1,
        tv: "Living room".into(),
        state: state.clone(),
    };
    match serde_json::from_slice(&welcome.encode().expect("encode")[4..]).expect("v1 reads it") {
        v1::Answer::Welcome { version, state, .. } => {
            assert_eq!(version, 1);
            assert_eq!(state.snapshot.queue.len(), 1);
            assert_eq!(state.snapshot.queue[0].track.replay_gain, None);
            assert_eq!(state.snapshot.state, v1::PlayState::Playing);
        }
        other => panic!("{other:?}"),
    }
    let message = Message::State { state };
    assert!(matches!(
        v1::message(&message.encode().expect("encode")),
        v1::Message::State { .. }
    ));
    // Every event the TV sends a phone of version 1; Unplayable not.
    for (event, _) in events() {
        let since = event.since();
        let message = Message::Event {
            event,
            status: Snapshot {
                queue: Vec::new(),
                ..snapshot()
            },
        };
        let frame = message.encode().expect("encode");
        match since {
            1 => assert!(matches!(v1::message(&frame), v1::Message::Event { .. })),
            _ => assert!(serde_json::from_slice::<v1::Message>(&frame[4..]).is_err()),
        }
    }
}

#[test]
fn every_value_of_the_engine_reads_in_version_1() {
    // Every value the engine can have; a new one has to be added here. The TV writes a state
    // once for all phones, so while version 1 is spoken a new value goes out as one it knows.
    let states = [
        engine::PlayState::Stopped,
        engine::PlayState::Buffering,
        engine::PlayState::Playing,
        engine::PlayState::Paused,
    ];
    for s in states {
        match s {
            engine::PlayState::Stopped
            | engine::PlayState::Buffering
            | engine::PlayState::Playing
            | engine::PlayState::Paused => {}
        }
    }
    let repeats = [
        engine::RepeatMode::Off,
        engine::RepeatMode::All,
        engine::RepeatMode::One,
    ];
    for r in repeats {
        match r {
            engine::RepeatMode::Off | engine::RepeatMode::All | engine::RepeatMode::One => {}
        }
    }
    if VERSIONS.oldest > 1 {
        return;
    }
    for state in states {
        for repeat in repeats {
            let status = engine::Snapshot {
                state,
                repeat,
                ..Default::default()
            };
            let message = Message::Event {
                event: Event::StateChanged(state.into()),
                status: Snapshot::from_engine(&status, false),
            };
            assert!(matches!(
                v1::message(&message.encode().expect("encode")),
                v1::Message::Event { .. }
            ));
            let message = Message::Event {
                event: Event::RepeatChanged(repeat.into()),
                status: Snapshot::from_engine(&status, true),
            };
            assert!(matches!(
                v1::message(&message.encode().expect("encode")),
                v1::Message::Event { .. }
            ));
        }
    }
}

#[test]
fn what_was_read_can_be_written_and_read_again() {
    // As fuzz/fuzz_targets/remote.rs holds: an event this side skipped is written as `null`.
    let message = br#"{"type":"event","event":"Confetti","status":{}}"#;
    let read = Message::decode(message).expect("read");
    let frame = read.encode().expect("write");
    assert_eq!(Message::decode(&frame[4..]).expect("read again"), read);
    assert_eq!(
        serde_json::to_string(&Event::Unknown(wire::Skipped)).expect("json"),
        "null"
    );
}

#[test]
fn a_tv_of_version_1_reads_a_phones_hello() {
    let hello = Hello::Hello {
        version: VERSIONS.oldest,
        newest: Some(VERSIONS.newest),
        phone: "ab".repeat(16),
        token: wire::Secret("cd".repeat(32)),
    };
    let json = &hello.encode().expect("encode")[4..];
    // It compares `version` with its own and skips `newest`.
    match serde_json::from_slice::<v1::Hello>(json).expect("v1 reads it") {
        v1::Hello::Hello { version, .. } => assert_eq!(version, 1),
        other => panic!("{other:?}"),
    }
    // And a TV reads the hello of a phone of version 1, which has no `newest`.
    let v1_hello = format!(
        r#"{{"type":"pair","version":1,"name":"Phone","spake":"{}"}}"#,
        "a".repeat(66)
    );
    assert!(matches!(
        Hello::decode(v1_hello.as_bytes()).expect("read"),
        Hello::Pair {
            version: 1,
            newest: None,
            ..
        }
    ));
}

#[test]
fn versions_agree_on_the_newest_both_speak() {
    use crate::Versions;
    let v = |oldest, newest| Versions { oldest, newest };
    // Phone of version 1 (only 1), one of this build, a later one that dropped 1.
    assert_eq!(VERSIONS.agree(v(1, 1)), Some(1));
    assert_eq!(VERSIONS.agree(VERSIONS), Some(VERSIONS.newest));
    assert_eq!(VERSIONS.agree(v(2, 9)), Some(2));
    assert_eq!(v(1, 1).agree(VERSIONS), Some(1));
    assert_eq!(VERSIONS.agree(v(3, 4)), None);
    // A range the wrong way round is none.
    assert_eq!(VERSIONS.agree(v(2, 1)), None);
    assert_eq!(VERSIONS.to_string(), "1-2");
}

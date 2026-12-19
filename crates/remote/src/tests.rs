// SPDX-License-Identifier: GPL-3.0-only
//! A TV receiver and phones in one process, without a server: pairing, keys, tokens, limits.
//! Playing songs from a server is tested in `crates/ffi/tests/tv.rs`.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use infrasonic_engine::Event;
use parking_lot::Mutex;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

use crate::wire::{Answer, Hello, Refusal};
use crate::*;

#[derive(Default)]
struct FakeHost {
    visualizer: Mutex<VisualizerState>,
    commands: Mutex<Vec<VisualizerCommand>>,
    equalizer: Mutex<Vec<EqualizerCommand>>,
    shown: Mutex<Vec<bool>>,
    plays: Mutex<usize>,
    servers: Mutex<Vec<ServerHandover>>,
    libraries: Mutex<Vec<(String, infrasonic_subsonic::Client)>>,
    codes: Mutex<Vec<Option<Code>>>,
}

impl Host for FakeHost {
    fn session(&self) -> Option<Arc<infrasonic_core::Session>> {
        None
    }
    fn visualizer(&self) -> VisualizerState {
        self.visualizer.lock().clone()
    }
    fn visualizer_command(&self, command: VisualizerCommand) {
        self.commands.lock().push(command);
    }
    fn equalizer_command(&self, command: EqualizerCommand) {
        self.equalizer.lock().push(command);
    }
    fn show_visualizer(&self, on: bool) {
        self.shown.lock().push(on);
    }
    fn phone_plays(&self) {
        *self.plays.lock() += 1;
    }
    fn use_server(&self, _phone: &str, server: ServerHandover) {
        self.servers.lock().push(server);
    }
    fn use_library(&self, phone: &str, relay: infrasonic_subsonic::Client) {
        self.libraries.lock().push((phone.to_string(), relay));
    }
    fn library(&self, phone: &str) -> Option<infrasonic_subsonic::Client> {
        let libraries = self.libraries.lock();
        Some(libraries.iter().find(|(p, _)| p == phone)?.1.clone())
    }
    fn pairing(&self, code: Option<Code>) {
        self.codes.lock().push(code);
    }
    fn phones_changed(&self) {}
}

struct Tv {
    receiver: Receiver,
    host: Arc<FakeHost>,
    _dir: tempfile::TempDir,
}

impl Tv {
    async fn start() -> Self {
        let dir = tempfile::tempdir().expect("dir");
        let host = Arc::new(FakeHost::default());
        let receiver = Receiver::start(localhost(0), dir.path(), "Living room", host.clone())
            .await
            .expect("receiver");
        Self {
            receiver,
            host,
            _dir: dir,
        }
    }

    fn addr(&self) -> SocketAddr {
        localhost(self.receiver.port())
    }

    async fn paired_phone(&self) -> PairedTv {
        let code = self.receiver.open_pairing().expect("code");
        pair(self.addr(), &code, "Phone", None).await.expect("pair")
    }
}

fn localhost(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

/// Wait until `f` holds; CI runners are slow.
async fn until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..500 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}

async fn next(updates: &mut mpsc::Receiver<Update>) -> Update {
    tokio::time::timeout(Duration::from_secs(10), updates.recv())
        .await
        .expect("an update in time")
        .expect("an update")
}

/// Skip updates until one that `f` takes.
async fn wait_update<T>(
    updates: &mut mpsc::Receiver<Update>,
    f: impl Fn(Update) -> Option<T>,
) -> T {
    loop {
        if let Some(t) = f(next(updates).await) {
            return t;
        }
    }
}

#[tokio::test]
async fn a_paired_phone_connects_and_controls_the_tv() {
    let tv = Tv::start().await;
    let paired = tv.paired_phone().await;
    assert_eq!(paired.name, "Living room");
    assert_eq!(paired.id, tv.receiver.id());
    assert_eq!(tv.receiver.phones().len(), 1);
    assert_eq!(tv.receiver.phones()[0].name, "Phone");
    assert_eq!(
        *tv.host.codes.lock(),
        vec![None],
        "pairing closes after a phone paired"
    );

    *tv.host.visualizer.lock() = VisualizerState {
        preset: Some("Geiss/Cosmic".into()),
        held: false,
    };
    let (phone, mut updates) = connect(tv.addr(), &paired).await.expect("connect");
    assert_eq!(phone.tv_name(), "Living room");
    assert_eq!(phone.state().server, None);
    assert_eq!(
        phone.state().visualizer.preset.as_deref(),
        Some("Geiss/Cosmic")
    );

    phone
        .send(Request::Visualizer {
            command: VisualizerCommand::Hold { on: true },
        })
        .expect("send");
    until("the visualizer command", || {
        !tv.host.commands.lock().is_empty()
    })
    .await;
    assert_eq!(
        tv.host.commands.lock()[0],
        VisualizerCommand::Hold { on: true }
    );

    phone
        .send(Request::ShowVisualizer { on: true })
        .expect("send");
    until("the visualizer on the TV's screen", || {
        *tv.host.shown.lock() == [true]
    })
    .await;

    // The TV reports what changes, the visualizer by looking at it.
    tv.host.visualizer.lock().held = true;
    let v = wait_update(&mut updates, |u| match u {
        Update::Visualizer(v) => Some(v),
        _ => None,
    })
    .await;
    assert!(v.held);
    assert!(phone.state().visualizer.held);
    tv.receiver.engine_event(&Event::VolumeChanged(40));
    let e = wait_update(&mut updates, |u| match u {
        Update::Event(e) => Some(e),
        _ => None,
    })
    .await;
    assert_eq!(e, Event::VolumeChanged(40));

    // Without a server the TV says so instead of failing silently.
    phone
        .send(Request::Play {
            ids: vec!["song-1".into()],
            start: 0,
        })
        .expect("send");
    let p = wait_update(&mut updates, |u| match u {
        Update::Problem(p) => Some(p),
        _ => None,
    })
    .await;
    assert!(p.contains("not connected"), "{p}");
    // Playing on the TV brings its app to the front, a pause or a skip does not.
    assert_eq!(*tv.host.plays.lock(), 1);
    phone
        .send(Request::Command {
            command: wire::Command::Pause,
        })
        .expect("send");
    let p = wait_update(&mut updates, |u| match u {
        Update::Problem(p) => Some(p),
        _ => None,
    })
    .await;
    assert!(p.contains("not connected"), "{p}");
    assert_eq!(*tv.host.plays.lock(), 1);

    let server = ServerHandover {
        name: "home".into(),
        url: "https://music.example".into(),
        credential: Credential::ApiKey {
            key: wire::Secret("key".into()),
        },
        allow_self_signed: false,
        pinned_certificate: None,
    };
    phone
        .send(Request::UseServer {
            server: server.clone(),
        })
        .expect("send");
    until("the server", || !tv.host.servers.lock().is_empty()).await;
    assert_eq!(tv.host.servers.lock()[0], server);
    // A name typed longer than a TV accepts and a password in the address: the TV gets the
    // server as it may show it, the password stays on the phone.
    phone
        .send(Request::UseServer {
            server: ServerHandover {
                name: format!("\u{202e}{}", "n".repeat(100)),
                url: " https://anna:secret@music.example/rest ".into(),
                ..server.clone()
            },
        })
        .expect("send");
    until("the second server", || tv.host.servers.lock().len() == 2).await;
    let handed = tv.host.servers.lock()[1].clone();
    assert_eq!(handed.name, "n".repeat(limits::NAME));
    assert_eq!(handed.url, "https://music.example/rest");

    // The phone's library through its relay: a client for that phone, pinning the relay.
    phone
        .send(Request::UseLibrary {
            library: LibraryHandover {
                url: "https://192.168.1.20:45231".into(),
                key: wire::Secret("ab".repeat(32)),
                certificate: "cd".repeat(32),
            },
        })
        .expect("send");
    until("the library", || !tv.host.libraries.lock().is_empty()).await;
    let (id, relay) = tv.host.libraries.lock()[0].clone();
    assert_eq!(id, tv.receiver.phones()[0].id);
    assert_eq!(relay.base_url().as_str(), "https://192.168.1.20:45231/");
    let wrong = Request::UseLibrary {
        library: LibraryHandover {
            url: "http://192.168.1.20:45231".into(),
            key: wire::Secret("ab".into()),
            certificate: "cd".repeat(32),
        },
    };
    assert!(wire::Wire::check(&wrong).is_err(), "only HTTPS");
}

fn equalizer(preset: Option<&str>) -> EqualizerState {
    EqualizerState {
        enabled: true,
        preset: preset.map(str::to_string),
        preamp: -2.0,
        gains: vec![1.0; limits::EQ_BANDS],
        presets: vec![EqualizerPreset {
            id: "bass".into(),
            name: "bass".into(),
            built_in: true,
        }],
        output_kind: "hdmi".into(),
        output: String::new(),
        per_device: true,
    }
}

#[tokio::test]
async fn a_phone_sees_and_changes_the_tvs_equalizer() {
    let tv = Tv::start().await;
    let paired = tv.paired_phone().await;
    // A phone connecting before the TV's app reported it sees none.
    let (phone, mut updates) = connect(tv.addr(), &paired).await.expect("connect");
    assert_eq!(phone.state().equalizer, None);
    tv.receiver.set_equalizer(equalizer(Some("bass")));
    let eq = wait_update(&mut updates, |u| match u {
        Update::Equalizer(eq) => Some(eq),
        _ => None,
    })
    .await;
    assert_eq!(eq, equalizer(Some("bass")));
    assert_eq!(phone.state().equalizer, Some(eq));

    let levels = EqualizerCommand::Levels {
        preamp: 0.0,
        gains: vec![3.0; limits::EQ_BANDS],
    };
    phone
        .send(Request::Equalizer {
            command: levels.clone(),
        })
        .expect("send");
    until("the equalizer command", || {
        !tv.host.equalizer.lock().is_empty()
    })
    .await;
    assert_eq!(tv.host.equalizer.lock()[0], levels);
    let wrong = Request::Equalizer {
        command: EqualizerCommand::Levels {
            preamp: 0.0,
            gains: vec![3.0; 1000],
        },
    };
    assert!(phone.send(wrong).is_err(), "one gain per band");

    // A phone connecting later gets it with the TV's state, within the limits.
    let mut long = equalizer(None);
    long.presets = (0..limits::EQ_PRESETS + 5)
        .map(|i| EqualizerPreset {
            id: format!("user:{i}"),
            name: "n".repeat(limits::NAME * 2),
            built_in: false,
        })
        .collect();
    tv.receiver.set_equalizer(long);
    drop(phone);
    let (phone, _updates) = connect(tv.addr(), &paired).await.expect("connect");
    let eq = phone.state().equalizer.expect("the TV's equalizer");
    assert_eq!(eq.presets.len(), limits::EQ_PRESETS);
    assert_eq!(eq.presets[0].name.chars().count(), limits::NAME);
}

#[tokio::test]
async fn pairing_needs_the_code_shown_and_stops_after_wrong_ones() {
    let tv = Tv::start().await;
    let wrong = Code::parse("000000").expect("code");
    let closed = pair(tv.addr(), &wrong, "Phone", None).await;
    assert!(
        matches!(closed, Err(Error::Refused(Refusal::PairingClosed))),
        "{closed:?}"
    );

    let code = tv.receiver.open_pairing().expect("code");
    let wrong = if code.as_str() == "000000" {
        "111111"
    } else {
        "000000"
    };
    let wrong = Code::parse(wrong).expect("code");
    for _ in 0..limits::WRONG_CODES_PER_CODE {
        let r = pair(tv.addr(), &wrong, "Phone", None).await;
        assert!(
            matches!(r, Err(Error::Refused(Refusal::WrongCode))),
            "{r:?}"
        );
    }
    // After three wrong codes the TV shows a new one; the old one is no good any more.
    let codes = tv.host.codes.lock().clone();
    let Some(Some(new)) = codes.last().cloned() else {
        panic!("no new code: {codes:?}");
    };
    if new != code {
        let r = pair(tv.addr(), &code, "Phone", None).await;
        assert!(
            matches!(r, Err(Error::Refused(Refusal::WrongCode))),
            "{r:?}"
        );
    }
    // Ten wrong codes in all close pairing until the TV opens it again.
    for _ in 0..limits::WRONG_CODES {
        let _ = pair(tv.addr(), &wrong, "Phone", None).await;
    }
    assert_eq!(tv.host.codes.lock().last(), Some(&None));
    let r = pair(tv.addr(), &new, "Phone", None).await;
    assert!(
        matches!(r, Err(Error::Refused(Refusal::PairingClosed))),
        "{r:?}"
    );
    assert!(tv.receiver.phones().is_empty());
    let code = tv.receiver.open_pairing().expect("code");
    pair(tv.addr(), &code, "Phone", None).await.expect("pair");
}

#[tokio::test]
async fn a_phone_accepts_only_the_tv_it_paired_with() {
    let tv = Tv::start().await;
    let paired = tv.paired_phone().await;
    // Another TV, which knows the phone's token (it copied the TV's phones), but not its key.
    let dir = tempfile::tempdir().expect("dir");
    std::fs::copy(
        tv._dir.path().join("phones.json"),
        dir.path().join("phones.json"),
    )
    .expect("copy");
    let other = Receiver::start(localhost(0), dir.path(), "Fake", tv.host.clone())
        .await
        .expect("receiver");
    let r = connect(localhost(other.port()), &paired).await;
    assert!(matches!(r, Err(Error::Io(_) | Error::Tls(_))), "{r:?}");
    connect(tv.addr(), &paired).await.expect("the right TV");
}

#[tokio::test]
async fn a_wrong_token_or_a_forgotten_phone_is_refused() {
    let tv = Tv::start().await;
    let paired = tv.paired_phone().await;
    let mut wrong = paired.clone();
    wrong.token = wire::Secret("00".repeat(32));
    let r = connect(tv.addr(), &wrong).await;
    assert!(
        matches!(r, Err(Error::Refused(Refusal::UnknownPhone))),
        "{r:?}"
    );

    let (phone, mut updates) = connect(tv.addr(), &paired).await.expect("connect");
    tv.receiver.forget(&paired.phone).expect("forget");
    wait_update(&mut updates, |u| {
        matches!(u, Update::Closed(_)).then_some(())
    })
    .await;
    assert!(!phone.is_open());
    let r = connect(tv.addr(), &paired).await;
    assert!(
        matches!(r, Err(Error::Refused(Refusal::UnknownPhone))),
        "{r:?}"
    );
}

#[tokio::test]
async fn phones_stay_paired_across_restarts() {
    let dir = tempfile::tempdir().expect("dir");
    let host = Arc::new(FakeHost::default());
    let start = || Receiver::start(localhost(0), dir.path(), "TV", host.clone());
    let receiver = start().await.expect("receiver");
    let code = receiver.open_pairing().expect("code");
    let paired = pair(localhost(receiver.port()), &code, "Phone", None)
        .await
        .expect("pair");
    drop(receiver);
    let receiver = start().await.expect("again");
    connect(localhost(receiver.port()), &paired)
        .await
        .expect("connect after a restart");
}

/// TLS to the TV as a phone does, for messages the phone API would not send.
async fn raw(tv: &Tv) -> tokio_rustls::client::TlsStream<TcpStream> {
    let (config, _) = tls::client_config(None).expect("config");
    let tcp = TcpStream::connect(tv.addr()).await.expect("tcp");
    tokio_rustls::TlsConnector::from(config)
        .connect(
            rustls::pki_types::ServerName::IpAddress(tv.addr().ip().into()),
            tcp,
        )
        .await
        .expect("tls")
}

#[tokio::test]
async fn a_phone_without_a_version_in_common_is_refused() {
    let tv = Tv::start().await;
    let paired = tv.paired_phone().await;
    // Only newer versions; and a range that is none.
    for (version, newest) in [
        (VERSIONS.newest + 1, None),
        (VERSIONS.newest + 1, Some(VERSIONS.newest + 5)),
        (VERSIONS.newest, Some(VERSIONS.oldest)),
    ] {
        let mut s = raw(&tv).await;
        let hello = Hello::Hello {
            version,
            newest,
            phone: paired.phone.clone(),
            token: paired.token.clone(),
        };
        wire::write_message(&mut s, &hello).await.expect("write");
        let answer: wire::Answer = wire::read_message(&mut s, limits::FRAME_TO_PHONE)
            .await
            .expect("answer");
        assert_eq!(
            answer,
            wire::Answer::Refused {
                reason: Refusal::Version
            },
            "{version}..{newest:?}"
        );
    }
}

/// A phone of `version`..`newest` says hello as it would; the welcome as JSON.
async fn hello_as(
    tv: &Tv,
    paired: &PairedTv,
    hello: &str,
) -> (
    tokio_rustls::client::TlsStream<TcpStream>,
    serde_json::Value,
) {
    let mut s = raw(tv).await;
    let hello = hello
        .replace("PHONE", &paired.phone)
        .replace("TOKEN", &paired.token.0);
    let mut frame = (hello.len() as u32).to_be_bytes().to_vec();
    frame.extend(hello.as_bytes());
    wire::write(&mut s, &frame).await.expect("hello");
    let welcome = wire::read(&mut s, limits::FRAME_TO_PHONE)
        .await
        .expect("welcome");
    (s, serde_json::from_slice(&welcome).expect("json"))
}

#[tokio::test]
async fn each_phone_gets_what_its_version_reads() {
    let tv = Tv::start().await;
    let paired = tv.paired_phone().await;
    // A phone of version 1, with its hello as it writes it, reads its welcome.
    let (mut old, welcome) = hello_as(
        &tv,
        &paired,
        r#"{"type":"hello","version":1,"phone":"PHONE","token":"TOKEN"}"#,
    )
    .await;
    match serde_json::from_value(welcome).expect("v1 reads it") {
        compat_tests::v1::Answer::Welcome { version, .. } => assert_eq!(version, 1),
        other => panic!("{other:?}"),
    }
    // A phone of this build.
    let (mut new, welcome) = hello_as(
        &tv,
        &paired,
        r#"{"type":"hello","version":1,"newest":2,"phone":"PHONE","token":"TOKEN"}"#,
    )
    .await;
    assert_eq!(welcome["version"], 2);

    // An event phones of version 1 do not know goes only to the newer phone.
    tv.receiver.engine_event(&Event::Unplayable {
        track: infrasonic_engine::Track::new("s", "Song"),
        damaged: false,
    });
    tv.receiver.engine_event(&Event::VolumeChanged(40));
    let next =
        |frame: Vec<u8>| -> serde_json::Value { serde_json::from_slice(&frame).expect("json") };
    let first = next(
        wire::read(&mut new, limits::FRAME_TO_PHONE)
            .await
            .expect("read"),
    );
    assert!(first["event"]["Unplayable"].is_object(), "{first}");
    let frame = wire::read(&mut old, limits::FRAME_TO_PHONE)
        .await
        .expect("read");
    match serde_json::from_slice(&frame).expect("v1 reads it") {
        compat_tests::v1::Message::Event { event, .. } => {
            assert_eq!(event, compat_tests::v1::Event::VolumeChanged(40))
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn strangers_cannot_send_much() {
    let tv = Tv::start().await;
    // A frame larger than a stranger may send ends the connection unread.
    let mut s = raw(&tv).await;
    s.write_all(&(64 * 1024u32).to_be_bytes())
        .await
        .expect("write");
    s.write_all(&[b' '; 1024]).await.expect("write");
    let mut buf = [0u8; 16];
    let n = s.read(&mut buf).await.unwrap_or(0);
    assert_eq!(n, 0, "the TV closes the connection");

    // A stranger that says nothing takes only a few places; the TV turns more from its address
    // away.
    let idle: Vec<TcpStream> = futures::future::join_all(
        (0..limits::HANDSHAKES_PER_PEER).map(|_| TcpStream::connect(tv.addr())),
    )
    .await
    .into_iter()
    .map(|r| r.expect("tcp"))
    .collect();
    let code = tv.receiver.open_pairing().expect("code");
    // The TV may not have seen all of them yet; wait until it turns one away.
    let mut turned_away = false;
    for _ in 0..100 {
        if pair(tv.addr(), &code, "Phone", None).await.is_err() {
            turned_away = true;
            break;
        }
        // A pairing that went through closes pairing; open it again.
        tv.receiver
            .forget(&tv.receiver.phones()[0].id)
            .expect("forget");
        tv.receiver.open_pairing().expect("code");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(turned_away);
    drop(idle);
    let code = tv.receiver.open_pairing().expect("code");
    let mut paired = None;
    for _ in 0..500 {
        if let Ok(p) = pair(tv.addr(), &code, "Phone", None).await {
            paired = Some(p);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        paired.is_some(),
        "places are free again once the strangers left"
    );
}

/// A connection from 127.0.0.2, another device to the TV; `None` where the system has only
/// 127.0.0.1 (macOS).
async fn from_elsewhere(tv: &Tv) -> Option<TcpStream> {
    from_address(tv, 2).await
}

/// A TCP connection from 127.0.0.`n`, if the system has that address.
async fn from_address(tv: &Tv, n: u8) -> Option<TcpStream> {
    let socket = tokio::net::TcpSocket::new_v4().ok()?;
    socket
        .bind(std::net::SocketAddr::from(([127, 0, 0, n], 0)))
        .ok()?;
    socket.connect(tv.addr()).await.ok()
}

#[tokio::test]
async fn a_device_with_many_addresses_cannot_lock_phones_out() {
    let tv = Tv::start().await;
    let paired = tv.paired_phone().await;
    if from_elsewhere(&tv).await.is_none() {
        eprintln!("no second loopback address here; skipped");
        return;
    }
    // Every place for connections that have not said who they are, and more, from addresses
    // that each stay within their own share.
    let mut idle = Vec::new();
    let addresses =
        u8::try_from(limits::HANDSHAKES / limits::HANDSHAKES_PER_PEER + 2).expect("few");
    for n in 2..2 + addresses {
        for _ in 0..limits::HANDSHAKES_PER_PEER {
            idle.extend(from_address(&tv, n).await);
        }
    }
    tokio::time::sleep(Duration::from_millis(200)).await;

    // The phone gets in all the same: the oldest of them made room.
    let started = std::time::Instant::now();
    let connected = connect(tv.addr(), &paired).await;
    assert!(connected.is_ok(), "{:?}", connected.err());
    assert!(started.elapsed() < limits::HANDSHAKE_TIME);
    drop(idle);
}

#[tokio::test]
async fn a_stranger_cannot_lock_phones_out() {
    let tv = Tv::start().await;
    if from_elsewhere(&tv).await.is_none() {
        eprintln!("no second loopback address here; skipped");
        return;
    }
    // The stranger starts pairing and stalls before the confirmation.
    let code = tv.receiver.open_pairing().expect("code");
    let (config, _) = tls::client_config(None).expect("config");
    let tcp = from_elsewhere(&tv).await.expect("tcp");
    let mut stalled = tokio_rustls::TlsConnector::from(config)
        .connect(
            rustls::pki_types::ServerName::IpAddress(tv.addr().ip().into()),
            tcp,
        )
        .await
        .expect("tls");
    let (_, message) = pairing::PhoneSide::start(&code);
    let hello = Hello::Pair {
        version: VERSIONS.oldest,
        newest: Some(VERSIONS.newest),
        name: "Stranger".into(),
        spake: hex::encode(message),
    };
    wire::write_message(&mut stalled, &hello)
        .await
        .expect("pair");
    let challenge: Answer = wire::read_message(&mut stalled, limits::FRAME_TO_PHONE)
        .await
        .expect("the stranger's turn");
    assert!(
        matches!(challenge, Answer::Challenge { .. }),
        "{challenge:?}"
    );
    // And it holds every other place it can get.
    let mut idle = Vec::new();
    for _ in 0..limits::HANDSHAKES {
        idle.extend(from_elsewhere(&tv).await);
    }
    tokio::time::sleep(Duration::from_millis(200)).await;

    // The phone pairs all the same, within the time it gives the TV.
    let started = std::time::Instant::now();
    let paired = pair(tv.addr(), &code, "Phone", None).await;
    assert!(paired.is_ok(), "{paired:?}");
    assert!(started.elapsed() < limits::HANDSHAKE_TIME);
    drop((idle, stalled));
}

#[tokio::test]
async fn the_tv_knows_which_phones_are_connected() {
    let tv = Tv::start().await;
    let paired = tv.paired_phone().await;
    assert!(!tv.receiver.is_connected(&paired.phone));
    let (a, _a) = connect(tv.addr(), &paired).await.expect("connect");
    let (b, _b) = connect(tv.addr(), &paired).await.expect("a second time");
    assert!(tv.receiver.is_connected(&paired.phone));
    drop(a);
    drop(b);
    until("both gone", || !tv.receiver.is_connected(&paired.phone)).await;
}

#[tokio::test]
async fn a_pairing_link_pins_the_tv() {
    let tv = Tv::start().await;
    let other = Tv::start().await;
    let code = tv.receiver.open_pairing().expect("code");
    let r = pair(tv.addr(), &code, "Phone", Some(other.receiver.id())).await;
    assert!(
        matches!(r, Err(Error::Io(_))),
        "the TLS handshake fails: {r:?}"
    );
    let paired = pair(tv.addr(), &code, "Phone", Some(tv.receiver.id()))
        .await
        .expect("the right TV");
    assert_eq!(paired.id, tv.receiver.id());
}

#[tokio::test]
async fn closing_sends_what_waits_first() {
    let tv = Tv::start().await;
    let paired = tv.paired_phone().await;
    let (phone, mut updates) = connect(tv.addr(), &paired).await.expect("connect");
    phone
        .send(Request::Visualizer {
            command: VisualizerCommand::Next,
        })
        .expect("send");
    phone.close();
    wait_update(&mut updates, |u| {
        matches!(u, Update::Closed(None)).then_some(())
    })
    .await;
    until("the last request", || {
        tv.host.commands.lock().contains(&VisualizerCommand::Next)
    })
    .await;
}

#[tokio::test]
async fn a_long_list_goes_in_pieces_behind_the_phones_other_requests() {
    let tv = Tv::start().await;
    let paired = tv.paired_phone().await;
    let (phone, mut updates) = connect(tv.addr(), &paired).await.expect("connect");
    let ids: Vec<String> = (0..2500).map(|i| format!("song-{i}")).collect();
    // 100 songs before the tapped one and all after it, in three pieces.
    assert_eq!(phone.play(&ids, 1200).expect("play"), 1400);
    phone
        .send(Request::Visualizer {
            command: VisualizerCommand::Next,
        })
        .expect("send");
    let mut problem = async || {
        wait_update(&mut updates, |u| match u {
            Update::Problem(p) => Some(p),
            _ => None,
        })
        .await
    };
    // The TV has no server: each piece gets its own answer, the next piece goes after it.
    assert!(problem().await.contains("not connected"));
    assert!(problem().await.contains("not connected"));
    assert!(tv.host.commands.lock().contains(&VisualizerCommand::Next));
    assert!(problem().await.contains("not connected"));
    // Only the first piece brings the TV's app to the front.
    assert_eq!(*tv.host.plays.lock(), 1);
}

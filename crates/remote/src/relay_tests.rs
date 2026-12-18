// SPDX-License-Identifier: GPL-3.0-only
//! The phone's relay between a TV's Subsonic client and a fake server: tokens, the endpoint
//! list, what passes up and down, streaming and limits. Navidrome behind the relay is tested
//! in `crates/ffi/tests/e2e.rs`.

use std::sync::Arc;

use infrasonic_subsonic::{self as ss, Auth, Client, StreamOptions};
use parking_lot::Mutex;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use wiremock::matchers::{
    body_string_contains, header, method, path, query_param, query_param_is_missing,
};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::relay::{self, Relay, Upstream};

const OK: &str = r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#;

/// The phone's server, which the test switches.
#[derive(Default)]
struct Phone(Mutex<Option<Client>>);

impl Upstream for Phone {
    fn client(&self) -> Option<Client> {
        self.0.lock().clone()
    }
}

fn upstream(url: &str) -> Client {
    Client::new(
        url,
        Auth::Token {
            username: "admin".into(),
            password: "admin".into(),
        },
    )
    .expect("client")
}

struct Setup {
    relay: Relay,
    phone: Arc<Phone>,
    server: MockServer,
    dir: tempfile::TempDir,
}

async fn setup() -> Setup {
    let server = MockServer::start().await;
    let phone = Arc::new(Phone(Mutex::new(Some(upstream(&server.uri())))));
    let dir = tempfile::tempdir().expect("dir");
    let relay = start(&dir, phone.clone()).await;
    Setup {
        relay,
        phone,
        server,
        dir,
    }
}

async fn start(dir: &tempfile::TempDir, phone: Arc<Phone>) -> Relay {
    let relay = Relay::start("127.0.0.1:0".parse().expect("addr"), dir.path(), phone)
        .await
        .expect("relay");
    relay.admit(LOOPBACK);
    relay
}

/// Where the TVs of these tests are: on the phone.
const LOOPBACK: std::net::IpAddr = std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

/// The TV's client, as it gets the relay handed over.
fn tv(relay: &Relay, token: &str) -> Client {
    Client::builder(
        &format!("https://127.0.0.1:{}", relay.port()),
        Auth::ApiKey { key: token.into() },
    )
    .trust_own_certificate(Some(relay.certificate()))
    .build()
    .expect("tv")
}

/// The TV's client for a phone's library, as `tv.rs` builds it on `UseLibrary`.
fn library_tv(relay: &Relay, token: &str) -> Client {
    Client::builder(
        &format!("https://127.0.0.1:{}", relay.port()),
        Auth::ApiKey { key: token.into() },
    )
    .trust_own_certificate(Some(relay.certificate()))
    .player_ids(true)
    .build()
    .expect("tv")
}

async fn ping_answers(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/rest/ping"))
        .and(query_param("u", "admin"))
        .and(query_param_is_missing("apiKey"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(OK, "application/json"))
        .mount(server)
        .await;
}

fn api_code(e: ss::Error) -> i32 {
    match e {
        ss::Error::Api { code, .. } => code,
        e => panic!("no Subsonic error: {e}"),
    }
}

#[tokio::test]
async fn a_tv_reaches_the_phones_server_with_its_token_and_only_there() {
    let s = setup().await;
    ping_answers(&s.server).await;
    let token = s.relay.grant("tv-1").expect("grant");
    let tv = tv(&s.relay, &token.0);
    tv.ping().await.expect("ping through the relay");

    let stranger = self::tv(&s.relay, &"00".repeat(32));
    assert_eq!(api_code(stranger.ping().await.expect_err("stranger")), 44);
    let garbage = self::tv(&s.relay, "not hex");
    assert_eq!(api_code(garbage.ping().await.expect_err("garbage")), 44);

    // Endpoints a player does not need are refused before anything goes out.
    assert_eq!(api_code(tv.start_scan().await.expect_err("scan")), 50);
    assert_eq!(
        api_code(tv.delete_playlist("1").await.expect_err("delete")),
        50
    );
    assert_eq!(api_code(tv.get_shares().await.expect_err("shares")), 50);
    let sent = s.server.received_requests().await.expect("recorded");
    assert_eq!(sent.len(), 1);
    // The phone's credentials go up, the TV's token does not.
    let query = sent[0].url.query().unwrap_or_default();
    assert!(query.contains("u=admin") && query.contains("t=") && query.contains("s="));
    assert!(!query.contains(&token.0));

    // A new token replaces the old one; a revoked TV reaches nothing.
    let again = s.relay.grant("tv-1").expect("again");
    assert_eq!(api_code(tv.ping().await.expect_err("old token")), 44);
    let tv = self::tv(&s.relay, &again.0);
    tv.ping().await.expect("new token");
    s.relay.revoke("tv-1").expect("revoke");
    assert_eq!(api_code(tv.ping().await.expect_err("revoked")), 44);
}

#[tokio::test]
async fn only_the_relays_certificate_is_trusted() {
    let s = setup().await;
    ping_answers(&s.server).await;
    let token = s.relay.grant("tv-1").expect("grant");
    let url = format!("https://127.0.0.1:{}", s.relay.port());
    let auth = Auth::ApiKey { key: token.0 };
    let other_pin = Client::builder(&url, auth.clone())
        .trust_own_certificate(Some(&"ab".repeat(32)))
        .build()
        .expect("client");
    assert!(other_pin.ping().await.is_err());
    let system = Client::new(&url, auth).expect("client");
    assert!(system.ping().await.is_err());
    assert_eq!(s.server.received_requests().await.map(|r| r.len()), Some(0));
}

#[tokio::test]
async fn a_token_is_for_the_server_it_was_granted_for() {
    let s = setup().await;
    ping_answers(&s.server).await;
    let other = MockServer::start().await;
    ping_answers(&other).await;
    let token = s.relay.grant("tv-1").expect("grant");
    let tv = tv(&s.relay, &token.0);
    tv.ping().await.expect("ping");

    *s.phone.0.lock() = Some(upstream(&other.uri()));
    assert_eq!(api_code(tv.ping().await.expect_err("another server")), 44);
    assert_eq!(other.received_requests().await.map(|r| r.len()), Some(0));

    *s.phone.0.lock() = None;
    assert_eq!(api_code(tv.ping().await.expect_err("no server")), 0);
    assert!(s.relay.grant("tv-2").is_err());

    *s.phone.0.lock() = Some(upstream(&s.server.uri()));
    tv.ping().await.expect("back");
}

#[tokio::test]
async fn audio_comes_with_ranges_and_only_the_headers_about_it() {
    let s = setup().await;
    let audio: Vec<u8> = (0..300_000u32).map(|i| i as u8).collect();
    Mock::given(method("GET"))
        .and(path("/rest/stream"))
        .and(query_param("id", "song"))
        .and(header("range", "bytes=100-"))
        .respond_with(
            ResponseTemplate::new(206)
                .insert_header("content-range", "bytes 100-299999/300000")
                .insert_header("set-cookie", "session=secret")
                .insert_header("x-server", "secret")
                .set_body_raw(audio[100..].to_vec(), "audio/flac"),
        )
        .mount(&s.server)
        .await;
    let token = s.relay.grant("tv-1").expect("grant");
    let tv = tv(&s.relay, &token.0);
    let r = tv
        .stream_http()
        .get(tv.stream_url("song", &StreamOptions::default()))
        .header("range", "bytes=100-")
        .header("cookie", "tv=1")
        .send()
        .await
        .expect("stream");
    assert_eq!(r.status(), 206);
    assert_eq!(r.headers()["content-range"], "bytes 100-299999/300000");
    assert_eq!(r.headers()["content-type"], "audio/flac");
    assert!(r.headers().get("set-cookie").is_none());
    assert!(r.headers().get("x-server").is_none());
    assert_eq!(r.bytes().await.expect("body").as_ref(), &audio[100..]);
    let sent = s.server.received_requests().await.expect("recorded");
    assert!(sent[0].headers.get("cookie").is_none());
}

#[tokio::test]
async fn audio_goes_on_to_the_tv_before_the_server_sent_all_of_it() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("addr"));
    let (more, wait) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(async move {
        let (mut tcp, _) = listener.accept().await.expect("accept");
        let mut request = vec![0u8; 8192];
        let _ = tcp.read(&mut request).await;
        let head = "HTTP/1.1 200 OK\r\ncontent-type: audio/flac\r\ncontent-length: 8\r\n\r\n";
        tcp.write_all(format!("{head}first").as_bytes())
            .await
            .expect("first");
        let _ = wait.await;
        tcp.write_all(b"!!!").await.expect("rest");
    });
    let s = setup().await;
    *s.phone.0.lock() = Some(upstream(&url));
    let token = s.relay.grant("tv-1").expect("grant");
    let tv = tv(&s.relay, &token.0);
    let mut r = tv
        .stream_http()
        .get(tv.stream_url("song", &StreamOptions::default()))
        .send()
        .await
        .expect("stream");
    assert_eq!(r.headers()["content-length"], "8");
    let first = r.chunk().await.expect("chunk").expect("first chunk");
    assert_eq!(first.as_ref(), b"first");
    more.send(()).expect("more");
    let rest = r.chunk().await.expect("chunk").expect("the rest");
    assert_eq!(rest.as_ref(), b"!!!");
}

#[tokio::test]
async fn forms_go_up_as_forms_within_a_limit() {
    let s = setup().await;
    Mock::given(method("POST"))
        .and(path("/rest/savePlayQueue"))
        .and(body_string_contains("u=admin"))
        .and(body_string_contains("id=song-1999"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(OK, "application/json"))
        .mount(&s.server)
        .await;
    let token = s.relay.grant("tv-1").expect("grant");
    let tv = tv(&s.relay, &token.0);
    let ids: Vec<(&str, String)> = (0..2000).map(|i| ("id", format!("song-{i}"))).collect();
    let r = tv
        .rest_request("savePlayQueue", &ids, true)
        .send()
        .await
        .expect("save");
    assert_eq!(r.status(), 200);
    let body = r.bytes().await.expect("body");
    ss::parse_response::<()>("savePlayQueue", &body, &[], false).expect("saved");
    let sent = s.server.received_requests().await.expect("recorded");
    assert!(!String::from_utf8_lossy(&sent[0].body).contains(&token.0));

    let huge: Vec<(&str, String)> = vec![("id", "x".repeat(600 * 1024))];
    let r = tv
        .rest_request("savePlayQueue", &huge, true)
        .send()
        .await
        .expect("huge");
    assert_eq!(r.status(), 413);
}

#[tokio::test]
async fn other_paths_and_methods_are_no_subsonic_requests() {
    let s = setup().await;
    ping_answers(&s.server).await;
    let token = s.relay.grant("tv-1").expect("grant");
    let tv = tv(&s.relay, &token.0);
    let base = tv.base_url().clone();
    let get = |p: &str| tv.stream_http().get(base.join(p).expect("url")).send();
    let r = get(&format!("rest/ping.view?apiKey={}&f=json", token.0))
        .await
        .expect("view");
    ss::parse_response::<()>("ping", &r.bytes().await.expect("body"), &[], false).expect("ok");
    assert_eq!(get("admin").await.expect("admin").status(), 404);
    assert_eq!(get("").await.expect("root").status(), 404);
    let put = tv
        .stream_http()
        .put(base.join("rest/ping").expect("url"))
        .send()
        .await
        .expect("put");
    assert_eq!(put.status(), 405);
}

#[tokio::test]
async fn the_relay_keeps_its_certificate_and_tokens() {
    let s = setup().await;
    ping_answers(&s.server).await;
    let token = s.relay.grant("tv-1").expect("grant");
    let certificate = s.relay.certificate().to_string();
    drop(s.relay);

    let relay = start(&s.dir, s.phone.clone()).await;
    assert_eq!(relay.certificate(), certificate);
    tv(&relay, &token.0).ping().await.expect("after a restart");
    drop(relay);

    // Forgetting the TV while no relay runs revokes it too.
    relay::revoke(s.dir.path(), "tv-1").expect("revoke");
    let relay = start(&s.dir, s.phone.clone()).await;
    assert_eq!(
        api_code(tv(&relay, &token.0).ping().await.expect_err("revoked")),
        44
    );
    let tokens = std::fs::read_to_string(s.dir.path().join("tvs.json")).expect("tokens");
    assert!(!tokens.contains(&token.0));
}

#[test]
fn only_home_networks_reach_the_relay() {
    let home = [
        "192.168.1.20",
        "10.0.0.5",
        "172.16.3.4",
        "169.254.1.1",
        "127.0.0.1",
        "::1",
        "fd00::1",
        "fe80::1",
        "::ffff:192.168.1.20",
    ];
    let away = [
        "100.101.102.103",
        "8.8.8.8",
        "2a00:1450::1",
        "fd7a:115c:a1e0::1",
        "::ffff:100.64.0.1",
    ];
    for ip in home {
        assert!(relay::in_home_network(ip.parse().expect("ip")), "{ip}");
    }
    for ip in away {
        assert!(!relay::in_home_network(ip.parse().expect("ip")), "{ip}");
    }
}

#[tokio::test]
async fn only_admitted_tvs_get_an_answer() {
    let mut s = setup().await;
    ping_answers(&s.server).await;
    let token = s.relay.grant("tv-1").expect("grant");
    s.relay = Relay::start(
        "127.0.0.1:0".parse().expect("addr"),
        s.dir.path(),
        s.phone.clone(),
    )
    .await
    .expect("relay");
    let tv = tv(&s.relay, &token.0);
    // A valid token is not enough: no TLS handshake before the phone admitted the TV.
    assert!(
        matches!(tv.ping().await, Err(ss::Error::Http(_))),
        "a relay that admitted nobody answers"
    );
    s.relay.admit(LOOPBACK);
    tv.ping().await.expect("admitted");
    assert!(s.server.received_requests().await.expect("recorded").len() == 1);
}

#[test]
fn a_tv_is_known_by_its_address_and_its_ipv6_network() {
    let ip = |s: &str| -> std::net::IpAddr { s.parse().expect("ip") };
    let same = [
        ("192.168.1.20", "192.168.1.20"),
        ("192.168.1.20", "::ffff:192.168.1.20"),
        // A temporary address of the same network.
        ("2001:db8:1:2::20", "2001:db8:1:2:a1b2:c3d4:e5f6:1"),
        ("fd00:1:2:3::20", "fd00:1:2:3::99"),
        ("fe80::20", "fe80::20"),
    ];
    let other = [
        ("192.168.1.20", "192.168.1.21"),
        ("2001:db8:1:2::20", "2001:db8:1:3::20"),
        // Every device on the link has an fe80::/64 address.
        ("fe80::20", "fe80::21"),
        ("::1", "::2"),
        ("192.168.1.20", "fe80::20"),
    ];
    for (tv, peer) in same {
        assert!(relay::same_device(ip(tv), ip(peer)), "{tv} {peer}");
    }
    for (tv, peer) in other {
        assert!(!relay::same_device(ip(tv), ip(peer)), "{tv} {peer}");
    }
}

/// A phone whose server cannot be reached, with songs of its own.
struct ServerDown(Vec<relay::LocalSong>);

impl Upstream for ServerDown {
    fn client(&self) -> Option<Client> {
        // Nothing listens on the discard port.
        Some(upstream("http://127.0.0.1:9"))
    }

    fn local_song(&self, id: &str) -> Option<relay::LocalSong> {
        self.0.iter().find(|s| s.song.id == id).cloned()
    }
}

#[tokio::test]
async fn a_tv_plays_the_phones_songs_while_the_server_is_down() {
    let dir = tempfile::tempdir().expect("dir");
    let file = dir.path().join("song");
    let audio: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(&file, &audio).expect("song");
    let song = ss::Child {
        id: "s1".into(),
        title: "On the phone".into(),
        content_type: Some("audio/flac".into()),
        duration: Some(3),
        ..Default::default()
    };
    let phone = Arc::new(ServerDown(vec![relay::LocalSong { song, file }]));
    let relay = Relay::start("127.0.0.1:0".parse().expect("addr"), dir.path(), phone)
        .await
        .expect("relay");
    relay.admit(LOOPBACK);
    let token = relay.grant("tv-1").expect("grant");
    let tv = tv(&relay, &token.0);

    let found = tv.get_song("s1").await.expect("the phone's song");
    assert_eq!(
        (found.title.as_str(), found.duration),
        ("On the phone", Some(3))
    );
    // A song the phone does not have needs the server.
    tv.get_song("s2").await.expect_err("not on the phone");

    let url = tv.stream_url("s1", &StreamOptions::default());
    let get = |range: Option<&str>| {
        let request = tv.stream_http().get(url.clone());
        match range {
            Some(r) => request.header("Range", r),
            None => request,
        }
        .send()
    };
    let whole = get(None).await.expect("whole");
    assert_eq!(whole.status(), 200);
    assert_eq!(whole.headers()["content-type"], "audio/flac");
    assert_eq!(whole.headers()["accept-ranges"], "bytes");
    assert_eq!(whole.bytes().await.expect("bytes"), audio);

    let part = get(Some("bytes=100000-100999")).await.expect("part");
    assert_eq!(part.status(), 206);
    assert_eq!(
        part.headers()["content-range"],
        "bytes 100000-100999/200000"
    );
    assert_eq!(part.bytes().await.expect("bytes"), audio[100_000..101_000]);

    let rest = get(Some("bytes=199990-")).await.expect("rest");
    assert_eq!(rest.bytes().await.expect("bytes"), audio[199_990..]);
    let end = get(Some("bytes=-5")).await.expect("end");
    assert_eq!(end.bytes().await.expect("bytes"), audio[199_995..]);

    let past = get(Some("bytes=300000-")).await.expect("past");
    assert_eq!(past.status(), 416);
    assert_eq!(past.headers()["content-range"], "bytes */200000");
}

#[test]
fn byte_ranges_are_one_range_within_the_file() {
    let r = |h| relay::byte_range(h, 100);
    assert_eq!(r("bytes=0-9"), Some(Ok((0, 9))));
    assert_eq!(r("bytes=90-"), Some(Ok((90, 99))));
    assert_eq!(r("bytes=90-500"), Some(Ok((90, 99))));
    assert_eq!(r("bytes=-10"), Some(Ok((90, 99))));
    assert_eq!(r("bytes=-500"), Some(Ok((0, 99))));
    assert_eq!(r("bytes=100-"), Some(Err(())));
    assert_eq!(r("bytes=9-0"), Some(Err(())));
    assert_eq!(r("bytes=-0"), Some(Err(())));
    // Several ranges, other units and nonsense: the whole file.
    assert_eq!(r("bytes=0-9,20-29"), None);
    assert_eq!(r("items=0-9"), None);
    assert_eq!(r("bytes=x-9"), None);
    assert_eq!(relay::byte_range("bytes=0-", 0), None);
}

/// A TV's player through the relay while the server is down: the phone's songs play whole.
#[tokio::test(flavor = "multi_thread")]
async fn the_tv_plays_the_phones_songs_through_the_relay_to_the_end() {
    use infrasonic_engine::Event;
    use infrasonic_engine::output::{NullOutputFactory, OutputSpec};
    let music = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/music/The Codec Quartet/Formats Live (2025)");
    let songs: Vec<relay::LocalSong> = [
        ("opus", "03 - Opus Song.opus", "audio/ogg"),
        ("mp3", "01 - MP3 Song.mp3", "audio/mpeg"),
        ("vorbis", "02 - Vorbis Song.ogg", "audio/ogg"),
    ]
    .into_iter()
    .map(|(id, file, content_type)| relay::LocalSong {
        song: ss::Child {
            id: id.into(),
            title: id.into(),
            content_type: Some(content_type.into()),
            ..Default::default()
        },
        file: music.join(file),
    })
    .collect();
    let dir = tempfile::tempdir().expect("dir");
    let relay = Relay::start(
        "127.0.0.1:0".parse().expect("addr"),
        dir.path(),
        Arc::new(ServerDown(songs.clone())),
    )
    .await
    .expect("relay");
    relay.admit(LOOPBACK);
    let token = relay.grant("tv-1").expect("grant");
    let spec = OutputSpec {
        sample_rate: 48_000,
        channels: 2,
    };
    let (session, mut events) = infrasonic_core::Session::with_client(
        tv(&relay, &token.0),
        ss::ServerInfo::default(),
        "relay",
        infrasonic_core::settings::Playback::default(),
        Box::new(NullOutputFactory::new(spec, 8.0)),
    );
    let children: Vec<ss::Child> = songs.iter().map(|s| s.song.clone()).collect();
    session.play_songs(&children, 0);
    let mut errors = Vec::new();
    let ended = tokio::time::timeout(std::time::Duration::from_secs(60), async {
        while let Some(e) = events.recv().await {
            match e {
                infrasonic_core::SessionEvent::Engine(Event::QueueEnded) => return,
                infrasonic_core::SessionEvent::Engine(Event::Error(e)) => errors.push(e),
                _ => {}
            }
        }
    })
    .await;
    assert!(ended.is_ok(), "the queue did not end; errors: {errors:?}");
    assert!(errors.is_empty(), "{errors:?}");
}

/// A phone without a server, with a local library of one song.
struct LibraryOnly {
    song: ss::Child,
    file: std::path::PathBuf,
}

impl Upstream for LibraryOnly {
    fn client(&self) -> Option<Client> {
        None
    }

    fn library_song(&self, id: &str) -> Option<ss::Child> {
        (id == self.song.id).then(|| self.song.clone())
    }

    fn library_file(&self, id: &str) -> Option<std::io::Result<std::fs::File>> {
        (id == self.song.id).then(|| std::fs::File::open(&self.file))
    }

    fn library_cover(&self, id: &str) -> Option<Vec<u8>> {
        (id == "local-album:1").then(|| b"\x89PNG and so on".to_vec())
    }

    fn library_lyrics(&self, id: &str) -> Option<Vec<ss::StructuredLyrics>> {
        (id == self.song.id).then(|| {
            vec![ss::StructuredLyrics {
                lang: "xxx".into(),
                line: vec![ss::LyricsLine {
                    start: None,
                    value: "la la".into(),
                }],
                ..Default::default()
            }]
        })
    }
}

#[tokio::test]
async fn a_tv_plays_the_phones_library_with_a_token_for_it_alone() {
    let dir = tempfile::tempdir().expect("dir");
    let file = dir.path().join("song.flac");
    let audio: Vec<u8> = (0..50_000u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(&file, &audio).expect("song");
    let song = ss::Child {
        id: "local:1".into(),
        title: "On the phone".into(),
        content_type: Some("audio/flac".into()),
        cover_art: Some("local-album:1".into()),
        ..Default::default()
    };
    let phone = Arc::new(LibraryOnly { song, file });
    let relay = Relay::start("127.0.0.1:0".parse().expect("addr"), dir.path(), phone)
        .await
        .expect("relay");
    relay.admit(LOOPBACK);
    // Without a server there is no token for one, but one for the library.
    relay.grant("tv-1").expect_err("no server");
    let token = relay.grant_library("tv-1").expect("grant");
    let tv = library_tv(&relay, &token.0);

    let found = tv.get_song("local:1").await.expect("the phone's song");
    assert_eq!(found.title, "On the phone");
    assert_eq!(
        api_code(tv.get_song("local:2").await.expect_err("none")),
        70
    );
    let response = tv
        .stream_http()
        .get(tv.stream_url("local:1", &StreamOptions::default()))
        .header("Range", "bytes=1000-")
        .send()
        .await
        .expect("stream");
    assert_eq!(response.status(), 206);
    assert_eq!(response.headers()["content-type"], "audio/flac");
    assert_eq!(response.bytes().await.expect("bytes"), audio[1000..]);
    let cover = tv
        .get_cover_art("local-album:1", None)
        .await
        .expect("cover");
    assert!(cover.starts_with(b"\x89PNG"));
    let lyrics = tv.get_lyrics_by_song_id("local:1").await.expect("lyrics");
    assert_eq!(lyrics[0].line[0].value, "la la");
    // Only what a player needs of a song.
    assert_eq!(
        api_code(tv.get_album("local-album:1").await.expect_err("album")),
        70
    );
    // The library's token reaches no server, and a server's token no library.
    assert_eq!(api_code(tv.ping().await.expect_err("no server")), 0);
    let stranger = self::tv(&relay, &"00".repeat(32));
    assert_eq!(
        api_code(stranger.get_song("local:1").await.expect_err("stranger")),
        44
    );

    // A new token for the library replaces the old one, not the one for a server.
    let again = relay.grant_library("tv-1").expect("again");
    assert_eq!(api_code(tv.get_song("local:1").await.expect_err("old")), 44);
    library_tv(&relay, &again.0)
        .get_song("local:1")
        .await
        .expect("new token");
    relay.revoke("tv-1").expect("revoke");
    assert_eq!(
        api_code(
            self::tv(&relay, &again.0)
                .get_song("local:1")
                .await
                .expect_err("revoked")
        ),
        44
    );
}

#[tokio::test]
async fn tokens_for_the_server_and_the_library_are_apart() {
    let s = setup().await;
    ping_answers(&s.server).await;
    let server = s.relay.grant("tv-1").expect("grant");
    let library = s.relay.grant_library("tv-1").expect("grant");
    tv(&s.relay, &server.0)
        .ping()
        .await
        .expect("the server's token");
    assert_eq!(
        api_code(tv(&s.relay, &library.0).ping().await.expect_err("library")),
        44
    );
    assert_eq!(
        api_code(
            tv(&s.relay, &server.0)
                .get_song("local:1")
                .await
                .expect_err("server")
        ),
        44
    );
}

/// Accepts any certificate: the tests below are about time, not about trust.
#[derive(Debug)]
struct AnyCertificate;

impl rustls::client::danger::ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::aws_lc_rs::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// A TLS connection to the relay at `port`, as anyone in the network can open one.
async fn tls_to(port: u16) -> tokio_rustls::client::TlsStream<tokio::net::TcpStream> {
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("TLS versions")
    .dangerous()
    .with_custom_certificate_verifier(Arc::new(AnyCertificate))
    .with_no_client_auth();
    let tcp = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect");
    tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect("127.0.0.1".try_into().expect("name"), tcp)
        .await
        .expect("TLS")
}

/// Red team (R2): the relay has [`limits::RELAY_CONNECTIONS`](crate::limits) places, so a
/// device that holds connections open could keep the TV out. One that is silent after TLS,
/// silent after an answer or sends its request a byte at a time is let go within the
/// handshake time.
#[tokio::test]
async fn silent_and_slow_connections_are_let_go() {
    let s = setup().await;
    ping_answers(&s.server).await;
    let token = s.relay.grant("tv-1").expect("grant");
    let deadline = crate::limits::HANDSHAKE_TIME + std::time::Duration::from_secs(3);
    let closed = |r: Result<std::io::Result<usize>, tokio::time::error::Elapsed>| {
        matches!(r, Ok(Ok(0) | Err(_)))
    };

    let mut silent = tls_to(s.relay.port()).await;
    let mut answered = tls_to(s.relay.port()).await;
    let mut slow = tls_to(s.relay.port()).await;
    let request = format!(
        "GET /rest/ping?apiKey={}&f=json HTTP/1.1\r\nhost: relay\r\n\r\n",
        token.0
    );
    answered
        .write_all(request.as_bytes())
        .await
        .expect("request");
    let mut buf = vec![0; 4096];
    let n = answered.read(&mut buf).await.expect("answer");
    assert!(buf[..n].starts_with(b"HTTP/1.1 200"), "the TV is answered");

    let dribble = tokio::spawn(async move {
        for b in b"GET /rest/ping?apiKey=".iter().cycle() {
            if slow.write_all(&[*b]).await.is_err() || slow.flush().await.is_err() {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        false
    });
    let started = std::time::Instant::now();
    assert!(
        closed(tokio::time::timeout(deadline, silent.read(&mut buf)).await),
        "silent after TLS"
    );
    assert!(
        closed(tokio::time::timeout(deadline, answered.read(&mut buf)).await),
        "silent after an answer"
    );
    assert!(
        tokio::time::timeout(deadline + std::time::Duration::from_secs(2), dribble)
            .await
            .expect("the slow request is cut off")
            .expect("task"),
        "a byte at a time"
    );
    assert!(started.elapsed() < deadline + std::time::Duration::from_secs(2));
}

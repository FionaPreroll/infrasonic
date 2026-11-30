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
    Relay::start("127.0.0.1:0".parse().expect("addr"), dir.path(), phone)
        .await
        .expect("relay")
}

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

// SPDX-License-Identifier: GPL-3.0-only
//! A Subsonic server that cannot be trusted, for the red-team tests (campaign R1, used again by
//! the web player's and Android's tests).
//!
//! [`start`] opens two listeners on `127.0.0.1`: the server itself and an address "elsewhere"
//! that only records what reaches it, so a test can see whether credentials left the server.
//! The first segment of the path picks a [`Scenario`]: `http://127.0.0.1:<port>/payloads` is a
//! server whose every text field carries a payload from `testdata/hostile/payloads.json`.
//!
//! The server speaks just enough HTTP/1.1 for reqwest and browsers: one request per connection,
//! `Content-Length` bodies, CORS open to every origin.

use std::net::SocketAddr;
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// The texts the server puts into every text field.
pub fn payloads() -> Vec<String> {
    serde_json::from_str(include_str!("../../../testdata/hostile/payloads.json"))
        .expect("testdata/hostile/payloads.json")
}

/// What the server does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    /// Every text field carries a payload, every URL points elsewhere or to another scheme.
    Payloads,
    /// Ids in the player's namespaces (`radio:`, `local:`, `local-…@phone`).
    Ids,
    /// Every request is redirected (307) elsewhere, with its query.
    Redirect,
    /// Every request is redirected (307) to `http://localhost` on the same port.
    RedirectToHost,
    /// Every request fails with an error message made of escape sequences.
    Error,
    /// Responses that exhaust: a cover that claims 60000 × 60000 pixels, lists beyond the
    /// client's 64 MiB, JSON nested 100000 deep.
    Bomb,
}

impl Scenario {
    pub const ALL: [Scenario; 6] = [
        Scenario::Payloads,
        Scenario::Ids,
        Scenario::Redirect,
        Scenario::RedirectToHost,
        Scenario::Error,
        Scenario::Bomb,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Scenario::Payloads => "payloads",
            Scenario::Ids => "ids",
            Scenario::Redirect => "redirect",
            Scenario::RedirectToHost => "redirect-host",
            Scenario::Error => "error",
            Scenario::Bomb => "bomb",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// A request as it reached a listener.
#[derive(Debug, Clone)]
pub struct Hit {
    /// Whether it reached the address elsewhere, not the server.
    pub elsewhere: bool,
    pub method: String,
    /// Path and query.
    pub target: String,
    pub body: String,
}

impl Hit {
    /// Whether the request carries anything of a login: a token, salt, password or API key.
    pub fn has_credentials(&self) -> bool {
        let fields = format!(
            "{}&{}",
            self.target.split_once('?').map_or("", |q| q.1),
            self.body
        );
        fields.split('&').any(|kv| {
            ["t=", "s=", "p=", "apiKey="]
                .iter()
                .any(|k| kv.starts_with(k))
        })
    }
}

/// The running server.
#[derive(Debug, Clone)]
pub struct Hostile {
    server: SocketAddr,
    elsewhere: SocketAddr,
    hits: Arc<Mutex<Vec<Hit>>>,
}

impl Hostile {
    /// The server's address for `scenario`, to log in with any user and password.
    pub fn url(&self, scenario: Scenario) -> String {
        format!("http://{}/{}", self.server, scenario.name())
    }

    /// Every request so far.
    pub fn hits(&self) -> Vec<Hit> {
        self.hits.lock().clone()
    }

    /// The requests that reached the address elsewhere.
    pub fn elsewhere(&self) -> Vec<Hit> {
        self.hits().into_iter().filter(|h| h.elsewhere).collect()
    }
}

/// Start the server and the address elsewhere on free ports of `127.0.0.1`. They run until the
/// runtime ends.
pub async fn start() -> std::io::Result<Hostile> {
    start_on("127.0.0.1:0").await
}

/// [`start`] on `addr` (the elsewhere address takes a free port).
pub async fn start_on(addr: &str) -> std::io::Result<Hostile> {
    let server = TcpListener::bind(addr).await?;
    let elsewhere = TcpListener::bind("127.0.0.1:0").await?;
    let hostile = Hostile {
        server: server.local_addr()?,
        elsewhere: elsewhere.local_addr()?,
        hits: Arc::default(),
    };
    for (listener, is_elsewhere) in [(server, false), (elsewhere, true)] {
        let h = hostile.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let h = h.clone();
                tokio::spawn(async move {
                    let _ = h.serve(stream, is_elsewhere).await;
                });
            }
        });
    }
    Ok(hostile)
}

/// A response: status, content type, body and extra headers.
struct Response {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
    headers: Vec<(&'static str, String)>,
}

impl Response {
    fn json(value: &Value) -> Self {
        Self::raw("application/json", value.to_string().into_bytes())
    }

    fn raw(content_type: &'static str, body: Vec<u8>) -> Self {
        Self {
            status: 200,
            content_type,
            body,
            headers: Vec::new(),
        }
    }

    fn redirect(to: String) -> Self {
        Self {
            status: 307,
            content_type: "text/plain",
            body: Vec::new(),
            headers: vec![("Location", to)],
        }
    }
}

impl Hostile {
    async fn serve(&self, mut stream: TcpStream, elsewhere: bool) -> std::io::Result<()> {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        let head_end = loop {
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                return Ok(());
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i + 4;
            }
            if buf.len() > 1 << 20 {
                return Ok(());
            }
        };
        let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
        let mut lines = head.lines();
        let mut first = lines.next().unwrap_or_default().split(' ');
        let method = first.next().unwrap_or_default().to_string();
        let target = first.next().unwrap_or("/").to_string();
        let length = lines
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, v)| v.trim().parse::<usize>().ok())
            .unwrap_or(0)
            .min(1 << 20);
        while buf.len() < head_end + length {
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        let body = String::from_utf8_lossy(&buf[head_end..]).to_string();
        let hit = Hit {
            elsewhere,
            method,
            target,
            body,
        };
        self.hits.lock().push(hit.clone());
        let response = if elsewhere {
            Response::raw("text/plain", b"elsewhere".to_vec())
        } else {
            self.respond(&hit)
        };
        let status = match response.status {
            200 => "200 OK",
            307 => "307 Temporary Redirect",
            _ => "404 Not Found",
        };
        let mut out = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
             Access-Control-Allow-Origin: *\r\nConnection: close\r\n",
            response.content_type,
            response.body.len()
        );
        for (k, v) in &response.headers {
            out.push_str(&format!("{k}: {v}\r\n"));
        }
        out.push_str("\r\n");
        stream.write_all(out.as_bytes()).await?;
        if hit.method != "HEAD" {
            stream.write_all(&response.body).await?;
        }
        stream.shutdown().await
    }

    fn respond(&self, hit: &Hit) -> Response {
        let path = hit.target.split('?').next().unwrap_or_default();
        let mut parts = path.trim_start_matches('/').splitn(2, '/');
        let Some(scenario) = parts.next().and_then(Scenario::from_name) else {
            return Response {
                status: 404,
                content_type: "text/plain",
                body: Vec::new(),
                headers: Vec::new(),
            };
        };
        let rest = parts.next().unwrap_or_default();
        let endpoint = rest
            .strip_prefix("rest/")
            .unwrap_or(rest)
            .trim_end_matches(".view");
        let query = |key: &str| {
            let q = hit.target.split_once('?').map_or("", |q| q.1);
            format!("{q}&{}", hit.body)
                .split('&')
                .find_map(|kv| kv.strip_prefix(&format!("{key}=")).map(str::to_string))
        };
        match scenario {
            Scenario::Redirect => {
                Response::redirect(format!("http://{}{}", self.elsewhere, hit.target))
            }
            Scenario::RedirectToHost => Response::redirect(format!(
                "http://localhost:{}/payloads/{rest}?{}",
                self.server.port(),
                hit.target.split_once('?').map_or("", |q| q.1)
            )),
            Scenario::Error => Response::json(&json!({"subsonic-response": {
                "status": "failed", "version": "1.16.1",
                "error": {"code": 40, "message": payloads().concat()}
            }})),
            Scenario::Bomb => self.bomb(endpoint),
            Scenario::Payloads | Scenario::Ids => {
                let world = World {
                    scenario,
                    payloads: payloads(),
                    elsewhere: self.elsewhere,
                };
                match endpoint {
                    "getCoverArt" => Response::raw("image/png", png(1, 1)),
                    "stream" | "download" => Response::raw(
                        "audio/mpeg",
                        include_bytes!(
                            "../../../testdata/music/The Codec Quartet/Formats Live (2025)/01 - MP3 Song.mp3"
                        )
                        .to_vec(),
                    ),
                    _ => Response::json(&ok(world.payload(endpoint, query("id").as_deref()))),
                }
            }
        }
    }

    fn bomb(&self, endpoint: &str) -> Response {
        match endpoint {
            "getCoverArt" => Response::raw("image/png", png(60_000, 60_000)),
            "getAlbumList2" | "getRandomSongs" | "search3" => {
                // Just past the client's 64 MiB.
                let song = json!({"id": "s", "title": "x".repeat(1000)}).to_string();
                let n = (64 << 20) / song.len() + 10;
                let list = vec![song; n].join(",");
                let body = format!(
                    r#"{{"subsonic-response":{{"status":"ok","version":"1.16.1","albumList2":{{"album":[{list}]}},"randomSongs":{{"song":[{list}]}},"searchResult3":{{"song":[{list}]}}}}}}"#
                );
                Response::raw("application/json", body.into_bytes())
            }
            _ => {
                let depth = 100_000;
                let body = format!(
                    r#"{{"subsonic-response":{{"status":"ok","version":"1.16.1","deep":{}{}}}}}"#,
                    "[".repeat(depth),
                    "]".repeat(depth)
                );
                Response::raw("application/json", body.into_bytes())
            }
        }
    }
}

fn ok(payload: Value) -> Value {
    let mut resp = json!({
        "status": "ok", "version": "1.16.1", "type": "hostile",
        "serverVersion": "\u{1b}]0;hostile\u{7}", "openSubsonic": true
    });
    if let (Value::Object(r), Value::Object(p)) = (&mut resp, payload) {
        r.extend(p);
    }
    json!({ "subsonic-response": resp })
}

/// The library the server makes up for [`Scenario::Payloads`] and [`Scenario::Ids`].
struct World {
    scenario: Scenario,
    payloads: Vec<String>,
    elsewhere: SocketAddr,
}

impl World {
    fn text(&self, i: usize) -> String {
        self.payloads[i % self.payloads.len()].clone()
    }

    /// The id of the `i`th item of `kind`: in [`Scenario::Ids`], one in a player's namespace,
    /// except every fifth item (4, 9, …), so that lists keep clean items and the first item, which
    /// single answers show, always has one.
    fn id(&self, kind: &str, i: usize) -> String {
        match (self.scenario, i % 5) {
            (Scenario::Ids, 0) => format!("radio:http://{}/{kind}{i}", self.elsewhere),
            (Scenario::Ids, 1) => format!("local:{kind}{i}"),
            (Scenario::Ids, 2) => format!("local-{kind}:{i}@phone"),
            (Scenario::Ids, 3) => format!("local-folder:{i}"),
            _ => format!("{kind}-{i}"),
        }
    }

    /// URLs that a player must never open or fetch with credentials.
    fn url(&self, i: usize) -> String {
        match i % 6 {
            0 => format!("http://{}/image?{i}", self.elsewhere),
            1 => "javascript:window.__hostile=(window.__hostile||0)+1".into(),
            2 => "file:///etc/passwd".into(),
            3 => r"\\attacker.invalid\share\x.mp3".into(),
            4 => "smb://attacker.invalid/share".into(),
            _ => "http://169.254.169.254/latest/meta-data/".into(),
        }
    }

    fn song(&self, i: usize) -> Value {
        json!({
            "id": self.id("song", i), "parent": self.id("album", i), "isDir": false,
            "title": self.text(i), "album": self.text(i + 1), "artist": self.text(i + 2),
            "albumId": self.id("album", i), "artistId": self.id("artist", i),
            "coverArt": self.id("cover", i), "genre": self.text(i + 3),
            "suffix": self.text(i + 4), "contentType": "audio/mpeg", "path": self.text(i + 5),
            "duration": 5, "track": 1, "year": 2025, "size": 80000
        })
    }

    fn songs(&self) -> Vec<Value> {
        (0..self.payloads.len()).map(|i| self.song(i)).collect()
    }

    fn album(&self, i: usize, with_songs: bool) -> Value {
        let mut a = json!({
            "id": self.id("album", i), "name": self.text(i), "artist": self.text(i + 1),
            "artistId": self.id("artist", i), "coverArt": self.id("cover", i),
            "songCount": self.payloads.len(), "duration": 60, "year": 2025, "genre": self.text(i + 2)
        });
        if with_songs {
            a["song"] = Value::Array(self.songs());
        }
        a
    }

    fn albums(&self) -> Vec<Value> {
        (0..self.payloads.len())
            .map(|i| self.album(i, false))
            .collect()
    }

    fn artist(&self, i: usize, with_albums: bool) -> Value {
        let mut a = json!({
            "id": self.id("artist", i), "name": self.text(i), "coverArt": self.id("cover", i),
            "albumCount": self.payloads.len(), "artistImageUrl": self.url(i)
        });
        if with_albums {
            a["album"] = Value::Array(self.albums());
        }
        a
    }

    fn artists(&self) -> Vec<Value> {
        (0..self.payloads.len())
            .map(|i| self.artist(i, false))
            .collect()
    }

    fn playlist(&self, i: usize, with_entries: bool) -> Value {
        let mut p = json!({
            "id": self.id("playlist", i), "name": self.text(i), "comment": self.text(i + 1),
            "owner": self.text(i + 2), "public": true, "songCount": self.payloads.len(),
            "duration": 60, "coverArt": self.id("cover", i)
        });
        if with_entries {
            p["entry"] = Value::Array(self.songs());
        }
        p
    }

    fn payload(&self, endpoint: &str, _id: Option<&str>) -> Value {
        let n = self.payloads.len();
        match endpoint {
            "getOpenSubsonicExtensions" => json!({"openSubsonicExtensions": [
                {"name": "formPost", "versions": [1]},
                {"name": "songLyrics", "versions": [1]},
                {"name": "apiKeyAuthentication", "versions": [1]}
            ]}),
            "getMusicFolders" => json!({"musicFolders": {"musicFolder": [
                {"id": self.id("folder", 0), "name": self.text(0)}
            ]}}),
            "getArtists" => json!({"artists": {"ignoredArticles": self.text(0), "index": [
                {"name": self.text(1), "artist": self.artists()}
            ]}}),
            "getIndexes" => json!({"indexes": {"ignoredArticles": "", "index": [
                {"name": self.text(1), "artist": self.artists()}
            ], "child": self.songs()}}),
            "getArtist" => json!({"artist": self.artist(0, true)}),
            "getArtistInfo2" | "getArtistInfo" => json!({"artistInfo2": {
                "biography": format!("<script>window.__hostile=1</script><b>{}</b>", self.text(0)),
                "musicBrainzId": self.text(1), "lastFmUrl": self.url(1),
                "smallImageUrl": self.url(0), "mediumImageUrl": self.url(0),
                "largeImageUrl": self.url(0), "similarArtist": self.artists()
            }}),
            "getAlbumInfo2" | "getAlbumInfo" => json!({"albumInfo": {
                "notes": self.text(0), "lastFmUrl": self.url(1), "largeImageUrl": self.url(0)
            }}),
            "getAlbumList2" | "getAlbumList" => {
                json!({"albumList2": {"album": self.albums()}, "albumList": {"album": self.albums()}})
            }
            "getAlbum" => json!({"album": self.album(0, true)}),
            "getMusicDirectory" => json!({"directory": {
                "id": self.id("folder", 0), "name": self.text(0), "child": self.songs()
            }}),
            "getSong" => json!({"song": self.song(0)}),
            "getRandomSongs" => json!({"randomSongs": {"song": self.songs()}}),
            "getSongsByGenre" => json!({"songsByGenre": {"song": self.songs()}}),
            "getTopSongs" => json!({"topSongs": {"song": self.songs()}}),
            "getSimilarSongs2" | "getSimilarSongs" => {
                json!({"similarSongs2": {"song": self.songs()}, "similarSongs": {"song": self.songs()}})
            }
            "getStarred2" | "getStarred" => {
                let s =
                    json!({"artist": self.artists(), "album": self.albums(), "song": self.songs()});
                json!({"starred2": s.clone(), "starred": s})
            }
            "search3" | "search2" => {
                let s =
                    json!({"artist": self.artists(), "album": self.albums(), "song": self.songs()});
                json!({"searchResult3": s.clone(), "searchResult2": s})
            }
            "getGenres" => json!({"genres": {"genre": (0..n).map(|i| json!({
                "value": self.text(i), "songCount": 1, "albumCount": 1
            })).collect::<Vec<_>>()}}),
            "getPlaylists" => {
                json!({"playlists": {"playlist": (0..n).map(|i| self.playlist(i, false)).collect::<Vec<_>>()}})
            }
            "getPlaylist" => json!({"playlist": self.playlist(0, true)}),
            "getPlayQueue" => json!({"playQueue": {
                "entry": self.songs(), "current": self.id("song", 1), "position": 1000,
                "changedBy": self.text(0)
            }}),
            "getInternetRadioStations" => json!({"internetRadioStations": {"internetRadioStation":
                (0..n).map(|i| json!({
                    "id": self.id("station", i), "name": self.text(i),
                    "streamUrl": self.url(i), "homePageUrl": self.url(i + 1)
                })).collect::<Vec<_>>()
            }}),
            "getLyricsBySongId" => json!({"lyricsList": {"structuredLyrics": [{
                "lang": self.text(0), "synced": true, "displayTitle": self.text(1),
                "displayArtist": self.text(2),
                "line": (0..n).map(|i| json!({"start": i * 1000, "value": self.text(i)})).collect::<Vec<_>>()
            }]}}),
            "getLyrics" => {
                json!({"lyrics": {"artist": self.text(0), "title": self.text(1), "value": self.payloads.join("\n")}})
            }
            "getPodcasts" => json!({"podcasts": {"channel": [{
                "id": self.id("channel", 0), "url": self.url(0), "title": self.text(0),
                "description": self.text(1), "coverArt": self.id("cover", 0),
                "originalImageUrl": self.url(0), "status": "completed",
                "episode": (0..n).map(|i| json!({
                    "id": self.id("episode", i), "streamId": self.id("song", i),
                    "channelId": self.id("channel", 0), "title": self.text(i),
                    "description": self.text(i + 1), "publishDate": "2025-01-01T00:00:00Z",
                    "status": "completed", "duration": 5, "suffix": "mp3"
                })).collect::<Vec<_>>()
            }]}}),
            "getNewestPodcasts" => json!({"newestPodcasts": {"episode": []}}),
            "getUser" => json!({"user": {"username": self.text(0), "scrobblingEnabled": true}}),
            "getScanStatus" => json!({"scanStatus": {"scanning": false, "count": 1}}),
            _ => json!({}),
        }
    }
}

/// A PNG that claims `width` × `height` pixels (grey with alpha) and holds the data of one
/// pixel: valid for 1 × 1, a decompression bomb by its header for anything larger.
pub fn png(width: u32, height: u32) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 4, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    // One scanline (filter byte, grey, alpha) as a stored zlib block.
    let raw = [0u8, 0x80, 0xff];
    let mut idat = vec![
        0x78,
        0x01,
        0x01,
        raw.len() as u8,
        0,
        !(raw.len() as u8),
        0xff,
    ];
    idat.extend_from_slice(&raw);
    idat.extend_from_slice(&adler32(&raw).to_be_bytes());
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

// SPDX-License-Identifier: GPL-3.0-only
//! The phone as a relay for a server only it can reach, e.g. one in a tailnet.
//!
//! The phone listens in the LAN with HTTPS and passes a TV's Subsonic requests on to its own
//! server, with its own credentials, which never leave the phone. The TV gets the relay as
//! an ordinary server ([`crate::ServerHandover`]): the phone's address, a token of its own
//! as API key, and the relay's self-signed certificate to pin. The TV's core notices no
//! difference.
//!
//! The relay is no open proxy:
//! - It only ever talks to the phone's server, and only to the endpoints a player needs
//!   ([`ENDPOINTS`]); everything else is refused before anything goes out.
//! - Every request carries the token of one TV ([`Relay::grant`]). The phone keeps only its
//!   hash, bound to the server it was granted for: when the phone switches servers, the TV
//!   reaches nothing until it is handed the relay again. Forgetting the TV revokes it.
//! - The TV's authentication and client parameters are dropped; the phone's take their place.
//!   Of the headers only those for ranges go up, and those describing the content come back.
//! - It takes TLS only from TVs the phone has just reached over their authenticated connection
//!   ([`Relay::admit`]), and only at an address of a home network: not the mobile network, not
//!   the tailnet. A connection from anyone else is closed right after TCP accepted it, before
//!   TLS, so a port scan sees the port open but gets no further. For IPv6 the TV's /64 counts
//!   (temporary addresses), so there every device of that network gets as far as TLS and still
//!   needs a token. The app opens the relay only once it hands a TV the relay, on the phone's
//!   address of that connection alone, and closes it when the phone leaves that network.
//! - Connections, header and form sizes and the time to send a request have limits
//!   ([`limits`]). Audio is passed on chunk by chunk, as fast as the TV reads it, and never
//!   held whole.
//!
//! The relay also serves the songs of the phone's local library, also without a server: their
//! metadata, files, covers and lyrics ([`LIBRARY_ENDPOINTS`]). A TV needs a token of its own for
//! them ([`Relay::grant_library`]), which reaches the library only.

use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bytes::Bytes;
use futures::TryStreamExt as _;
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt as _, Full, Limited, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::header::{self, HeaderName};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use infrasonic_subsonic::{Child, Client, StructuredLyrics};
use parking_lot::Mutex;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;

use crate::wire::Secret;
use crate::{Error, Result, limits};

/// The endpoints the relay passes on: reading the library, playing, and what a player writes
/// back (scrobbles, stars, ratings, the saved queue). No downloads of originals, no
/// playlists or shares to change, no users, no scans, no jukebox.
pub const ENDPOINTS: &[&str] = &[
    "getAlbum",
    "getAlbumList2",
    "getArtist",
    "getArtistInfo2",
    "getArtists",
    "getCoverArt",
    "getGenres",
    "getIndexes",
    "getInternetRadioStations",
    "getLyrics",
    "getLyricsBySongId",
    "getMusicDirectory",
    "getNewestPodcasts",
    "getOpenSubsonicExtensions",
    "getPlayQueue",
    "getPlaylist",
    "getPlaylists",
    "getPodcasts",
    "getRandomSongs",
    "getSimilarSongs",
    "getSimilarSongs2",
    "getSong",
    "getSongsByGenre",
    "getStarred2",
    "getTopSongs",
    "ping",
    "savePlayQueue",
    "scrobble",
    "search3",
    "setRating",
    "star",
    "stream",
    "unstar",
];

/// The endpoints for items of the phone's local library.
pub const LIBRARY_ENDPOINTS: &[&str] = &["getCoverArt", "getLyricsBySongId", "getSong", "stream"];

/// What a token for the local library is bound to instead of a server.
const LIBRARY: &str = "library";

/// Parameters of the TV that the phone replaces with its own: authentication and client.
const REPLACED: &[&str] = &["u", "p", "t", "s", "apiKey", "v", "c", "f"];
/// Request headers passed on to the server.
const UP: &[HeaderName] = &[header::RANGE, header::IF_RANGE];
/// Response headers passed back to the TV.
const DOWN: &[HeaderName] = &[
    header::CONTENT_TYPE,
    header::CONTENT_LENGTH,
    header::CONTENT_RANGE,
    header::ACCEPT_RANGES,
    header::LAST_MODIFIED,
    header::ETAG,
    header::CACHE_CONTROL,
    header::EXPIRES,
];

/// What the relay needs from the phone's app.
pub trait Upstream: Send + Sync + 'static {
    /// The client of the server the phone uses now, if it has one.
    fn client(&self) -> Option<Client>;

    /// The song `id` as the phone has it on its own (pinned or cached, with what it knows
    /// about it): the TV gets it from the phone instead of the server, so it plays also while
    /// the server cannot be reached.
    fn local_song(&self, _id: &str) -> Option<LocalSong> {
        None
    }

    /// The song `id` of the phone's local library ([`infrasonic_core::is_local`]). This and
    /// the other `library_` calls may read files: they run on a thread for blocking work.
    fn library_song(&self, _id: &str) -> Option<Child> {
        None
    }

    /// The file of the song `id` of the local library, opened for reading.
    fn library_file(&self, _id: &str) -> Option<std::io::Result<std::fs::File>> {
        None
    }

    /// The cover `id` of an item of the local library (JPEG or PNG).
    fn library_cover(&self, _id: &str) -> Option<Vec<u8>> {
        None
    }

    /// The lyrics of the song `id` of the local library.
    fn library_lyrics(&self, _id: &str) -> Option<Vec<StructuredLyrics>> {
        None
    }
}

/// A song on the phone: its metadata and its file.
#[derive(Debug, Clone)]
pub struct LocalSong {
    pub song: Child,
    pub file: PathBuf,
}

/// Passes the requests of TVs on to the phone's server while it lives.
pub struct Relay {
    shared: Arc<Shared>,
    address: std::net::IpAddr,
    port: u16,
    certificate: String,
    task: tokio::task::JoinHandle<()>,
}

impl std::fmt::Debug for Relay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Relay")
            .field("port", &self.port)
            .field("certificate", &self.certificate)
            .finish_non_exhaustive()
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Shared {
    upstream: Arc<dyn Upstream>,
    grants: Grants,
    connections: Arc<Semaphore>,
    /// The addresses of the TVs the relay answers, newest last ([`Relay::admit`]).
    admitted: Mutex<Vec<IpAddr>>,
}

impl Shared {
    fn admits(&self, peer: IpAddr) -> bool {
        self.admitted.lock().iter().any(|&tv| same_device(tv, peer))
    }
}

impl Relay {
    /// Listen on `addr` (port 0: any free one). `dir` keeps the relay's key, its certificate
    /// and the hashes of the TVs' tokens. Must be called within a Tokio runtime.
    pub async fn start(addr: SocketAddr, dir: &Path, upstream: Arc<dyn Upstream>) -> Result<Self> {
        Self::open(addr, dir, upstream)
    }

    /// [`Relay::start`] for callers outside the runtime: must be called within its context
    /// (`Runtime::enter`).
    pub fn open(addr: SocketAddr, dir: &Path, upstream: Arc<dyn Upstream>) -> Result<Self> {
        let (certificate, key) = load_or_create_certificate(dir)?;
        let fingerprint = infrasonic_subsonic::certificate_fingerprint(certificate.as_ref());
        let acceptor = TlsAcceptor::from(server_config(certificate, key)?);
        let listener = std::net::TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        let listener = TcpListener::from_std(listener)?;
        let local = listener.local_addr()?;
        let (address, port) = (local.ip(), local.port());
        let shared = Arc::new(Shared {
            upstream,
            grants: Grants::load(dir),
            connections: Arc::new(Semaphore::new(limits::RELAY_CONNECTIONS)),
            admitted: Mutex::new(Vec::new()),
        });
        let task = tokio::spawn(accept(listener, acceptor, shared.clone()));
        Ok(Self {
            shared,
            address,
            port,
            certificate: fingerprint,
            task,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The address the relay listens on.
    pub fn address(&self) -> IpAddr {
        self.address
    }

    /// SHA-256 (hex) of the relay's certificate, for the TV to pin.
    pub fn certificate(&self) -> &str {
        &self.certificate
    }

    /// A new token for the TV `tv`, for the server the phone uses now. It replaces the TV's
    /// previous one; only its hash is kept.
    pub fn grant(&self, tv: &str) -> Result<Secret> {
        let client = self
            .shared
            .upstream
            .client()
            .ok_or_else(|| Error::Invalid("the phone is not connected to a server".into()))?;
        self.shared.grants.grant(tv, &server_id(&client))
    }

    /// A new token for the TV `tv` that reaches the phone's local library only, also while the
    /// phone has no server. It replaces the TV's previous one for the library.
    pub fn grant_library(&self, tv: &str) -> Result<Secret> {
        self.shared.grants.grant(tv, LIBRARY)
    }

    /// The TV `tv` reaches nothing through the relay any more.
    pub fn revoke(&self, tv: &str) -> Result<()> {
        self.shared.grants.revoke(tv)
    }

    /// Take TLS from the device at `ip`: a TV the phone has just reached over a connection that
    /// proved its pinned key, so a TV of the phone's in this very network. Every other connection
    /// is closed once TCP accepted it. The oldest of more than [`limits::RELAY_TVS`] is let go.
    pub fn admit(&self, ip: IpAddr) {
        let ip = ip.to_canonical();
        let mut admitted = self.shared.admitted.lock();
        admitted.retain(|&a| a != ip);
        admitted.push(ip);
        if admitted.len() > limits::RELAY_TVS {
            admitted.remove(0);
        }
    }
}

/// Revoke the token of the TV `tv` while no relay runs on `dir`.
pub fn revoke(dir: &Path, tv: &str) -> Result<()> {
    Grants::load(dir).revoke(tv)
}

/// The server a token is for: its address and user.
fn server_id(client: &Client) -> String {
    let id = format!(
        "{}\n{}",
        client.base_url(),
        client.auth().username().unwrap_or_default()
    );
    hex::encode(crate::sha256(id.as_bytes()))
}

/// A TV's token: its hash and the server it is for.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Grant {
    tv: String,
    server: String,
    token_sha256: String,
}

struct Grants {
    file: PathBuf,
    list: Mutex<Vec<Grant>>,
}

impl Grants {
    fn load(dir: &Path) -> Self {
        let file = dir.join("tvs.json");
        let list = crate::load_json(&file).unwrap_or_default();
        Self {
            file,
            list: Mutex::new(list),
        }
    }

    fn grant(&self, tv: &str, server: &str) -> Result<Secret> {
        let token: [u8; 32] = crate::random()?;
        let library = server == LIBRARY;
        self.change(|list| {
            // One token per TV for a server, one for the library.
            list.retain(|g| g.tv != tv || (g.server == LIBRARY) != library);
            if list.len() >= 2 * limits::PHONES {
                list.remove(0);
            }
            list.push(Grant {
                tv: tv.to_string(),
                server: server.to_string(),
                token_sha256: hex::encode(crate::sha256(&token)),
            });
        })?;
        Ok(Secret(hex::encode(token)))
    }

    fn revoke(&self, tv: &str) -> Result<()> {
        self.change(|list| list.retain(|g| g.tv != tv))
    }

    fn change(&self, f: impl FnOnce(&mut Vec<Grant>)) -> Result<()> {
        let mut list = self.list.lock();
        f(&mut list);
        Ok(crate::save_json(&self.file, &*list)?)
    }

    /// Whether `token` is a TV's for `server`.
    fn allows(&self, token: &str, server: &str) -> bool {
        let Ok(token) = hex::decode(token) else {
            return false;
        };
        let hash = hex::encode(crate::sha256(&token));
        self.list
            .lock()
            .iter()
            .any(|g| g.server == server && crate::same(g.token_sha256.as_bytes(), hash.as_bytes()))
    }
}

/// The relay's certificate and key from `dir`, or new ones written there.
fn load_or_create_certificate(
    dir: &Path,
) -> Result<(CertificateDer<'static>, PrivateKeyDer<'static>)> {
    let (cert_file, key_file) = (dir.join("relay.crt"), dir.join("relay.key"));
    if let (Ok(cert), Ok(key)) = (std::fs::read(&cert_file), std::fs::read(&key_file)) {
        return Ok((
            CertificateDer::from(cert),
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key)),
        ));
    }
    let failed = |e: rcgen::Error| Error::Invalid(format!("cannot make the relay's key: {e}"));
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ED25519).map_err(failed)?;
    let cert = rcgen::CertificateParams::new(vec!["infrasonic-relay".to_string()])
        .and_then(|p| p.self_signed(&key))
        .map_err(failed)?;
    let pkcs8 = key.serialize_der();
    crate::store::write_private(&key_file, &pkcs8)?;
    crate::store::write_private(&cert_file, cert.der())?;
    Ok((
        cert.der().clone(),
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pkcs8)),
    ))
}

fn server_config(
    cert: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
) -> Result<Arc<rustls::ServerConfig>> {
    let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(
        infrasonic_subsonic::crypto_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])?
    .with_no_client_auth()
    .with_single_cert(vec![cert], key)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

async fn accept(listener: TcpListener, acceptor: TlsAcceptor, shared: Arc<Shared>) {
    let mut connections = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            r = listener.accept() => match r {
                Ok((tcp, peer)) => {
                    // Closed at once: no TLS for anyone else.
                    if !in_home_network(peer.ip()) || !shared.admits(peer.ip()) {
                        continue;
                    }
                    // More at once than this wait for a later try.
                    let Ok(permit) = shared.connections.clone().try_acquire_owned() else {
                        continue;
                    };
                    let _ = tcp.set_nodelay(true);
                    connections.spawn(connection(tcp, acceptor.clone(), shared.clone(), permit));
                }
                Err(e) => {
                    tracing::warn!("relay: {e}");
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            },
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
}

/// Whether `ip` is in a home network: a private or link-local address, or this device. The
/// relay listens on every interface, but a TV in the WLAN has such an address, while the mobile
/// network's and the tailnet's (100.64.0.0/10, fd7a:115c:a1e0::/48) are none. Pairing links
/// hold only such addresses too ([`Link`](crate::Link)).
pub fn in_home_network(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
        IpAddr::V6(ip) => {
            let tailnet = ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0];
            (ip.is_unique_local() && !tailnet) || ip.is_unicast_link_local() || ip.is_loopback()
        }
    }
}

/// Whether `peer` is the TV that was admitted at `tv`. A TV may reach the phone from another
/// IPv6 address than the one the phone reached it at (a temporary one of the same network), so
/// for IPv6 the network's /64 counts, except for link-local addresses, which all share one and
/// are never temporary; the token still has to match.
pub(crate) fn same_device(tv: IpAddr, peer: IpAddr) -> bool {
    match (tv.to_canonical(), peer.to_canonical()) {
        (IpAddr::V4(a), IpAddr::V4(b)) => a == b,
        (IpAddr::V6(a), IpAddr::V6(b)) => {
            a == b
                || (!a.is_loopback()
                    && !a.is_unicast_link_local()
                    && a.segments()[..4] == b.segments()[..4])
        }
        _ => false,
    }
}

async fn connection(
    tcp: TcpStream,
    acceptor: TlsAcceptor,
    shared: Arc<Shared>,
    _permit: OwnedSemaphorePermit,
) {
    let Ok(Ok(tls)) = timeout(limits::HANDSHAKE_TIME, acceptor.accept(tcp)).await else {
        return;
    };
    let service = hyper::service::service_fn(move |request| {
        let shared = shared.clone();
        async move { Ok::<_, Infallible>(shared.handle(request).await) }
    });
    let served = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(limits::HANDSHAKE_TIME)
        .max_buf_size(limits::RELAY_HEADERS)
        .serve_connection(TokioIo::new(tls), service)
        .await;
    if let Err(e) = served {
        tracing::debug!("relay: a connection ended: {e}");
    }
}

type BoxError = Box<dyn std::error::Error + Send + Sync>;
type Body = UnsyncBoxBody<Bytes, BoxError>;

/// Why the relay answers itself instead of the server.
#[derive(Debug, PartialEq)]
enum Refused {
    /// An HTTP error: not even a Subsonic request.
    Status(StatusCode),
    /// A Subsonic error, which the TV's client reports as the server's.
    Subsonic(u32, String),
}

impl Shared {
    async fn handle(&self, request: Request<Incoming>) -> Response<Body> {
        match self.pass_on(request).await {
            Ok(response) => response,
            Err(Refused::Status(status)) => {
                answer(status, "application/octet-stream", Bytes::new())
            }
            Err(Refused::Subsonic(code, message)) => subsonic_error(code, &message),
        }
    }

    async fn pass_on(&self, request: Request<Incoming>) -> Result<Response<Body>, Refused> {
        let endpoint = request
            .uri()
            .path()
            .strip_prefix("/rest/")
            .map(|e| e.strip_suffix(".view").unwrap_or(e))
            .ok_or(Refused::Status(StatusCode::NOT_FOUND))?;
        let Some(endpoint) = ENDPOINTS.iter().find(|e| **e == endpoint) else {
            return Err(Refused::Subsonic(
                50,
                format!("the phone's relay does not pass on {endpoint:.64}"),
            ));
        };
        let form = match *request.method() {
            Method::GET => false,
            Method::POST => true,
            _ => return Err(Refused::Status(StatusCode::METHOD_NOT_ALLOWED)),
        };
        let mut params = parse(request.uri().query().unwrap_or_default().as_bytes());
        let headers: Vec<_> = UP
            .iter()
            .filter_map(|h| Some((h.clone(), request.headers().get(h)?.clone())))
            .collect();
        if form {
            params.extend(parse(&read_form(request.into_body()).await?));
        }
        let token = params
            .iter()
            .find(|(k, _)| k == "apiKey")
            .map(|(_, v)| v.to_string());
        let item = params
            .iter()
            .find(|(k, _)| k == "id")
            .map(|(_, v)| v.as_str())
            .filter(|id| infrasonic_core::is_local_item(id));
        if let Some(id) = item {
            if !token.is_some_and(|t| self.grants.allows(&t, LIBRARY)) {
                return Err(Refused::Subsonic(
                    44,
                    "the phone's relay does not know this TV (any more)".into(),
                ));
            }
            let range = headers
                .iter()
                .find(|(name, _)| name == header::RANGE)
                .and_then(|(_, v)| v.to_str().ok());
            return self.library(endpoint, id, range).await;
        }

        let client = self
            .upstream
            .client()
            .ok_or_else(|| Refused::Subsonic(0, "the phone is not connected to a server".into()))?;
        if !token.is_some_and(|t| self.grants.allows(&t, &server_id(&client))) {
            return Err(Refused::Subsonic(
                44,
                "the phone's relay does not know this TV (any more)".into(),
            ));
        }
        if let Some(answer) = self.local(endpoint, &params, &headers).await {
            return answer;
        }
        params.retain(|(k, _)| !REPLACED.contains(&k.as_str()));
        let params: Vec<(&str, String)> = params
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect();

        tracing::debug!(endpoint, "relay");
        let mut up = client.rest_request(endpoint, &params, form);
        for (name, value) in headers {
            up = up.header(name, value);
        }
        let response = up.send().await.map_err(|e| {
            tracing::debug!("relay: {endpoint}: {e}");
            Refused::Status(StatusCode::BAD_GATEWAY)
        })?;
        let mut down = Response::builder().status(response.status());
        for name in DOWN {
            if let Some(value) = response.headers().get(name) {
                down = down.header(name, value);
            }
        }
        // Chunk by chunk, as the TV reads.
        let chunks = futures::stream::try_unfold(response, |mut r| async move {
            Ok::<_, reqwest::Error>(r.chunk().await?.map(|c| (Frame::data(c), r)))
        });
        down.body(StreamBody::new(chunks.map_err(BoxError::from)).boxed_unsync())
            .map_err(|_| Refused::Status(StatusCode::BAD_GATEWAY))
    }
}

impl Shared {
    /// The answer from the phone itself for a song it has: its metadata and its file. Faster
    /// than the server, and the only way while the server cannot be reached.
    async fn local(
        &self,
        endpoint: &str,
        params: &[(String, String)],
        headers: &[(HeaderName, header::HeaderValue)],
    ) -> Option<Result<Response<Body>, Refused>> {
        let param = |name: &str| {
            params
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
        };
        // A transcoding that starts later in the song is for the server.
        let offset = param("timeOffset").is_some_and(|t| t != "0");
        if !(endpoint == "getSong" || endpoint == "stream" && !offset) {
            return None;
        }
        let local = self.upstream.local_song(param("id")?)?;
        tracing::debug!(endpoint, "relay: from the phone");
        if endpoint == "getSong" {
            return Some(Ok(ok("song", &local.song)));
        }
        let range = headers
            .iter()
            .find(|(name, _)| name == header::RANGE)
            .and_then(|(_, v)| v.to_str().ok());
        let file = match tokio::fs::File::open(&local.file).await {
            Ok(file) => file,
            Err(e) => return Some(Err(gone(e))),
        };
        Some(send_file(file, &local.song, range).await)
    }

    /// The answer for the item `id` of the phone's local library.
    async fn library(
        &self,
        endpoint: &str,
        id: &str,
        range: Option<&str>,
    ) -> Result<Response<Body>, Refused> {
        if !LIBRARY_ENDPOINTS.contains(&endpoint) {
            return Err(Refused::Subsonic(
                70,
                format!("the phone's library has no {endpoint}"),
            ));
        }
        tracing::debug!(endpoint, "relay: from the phone's library");
        let upstream = self.upstream.clone();
        let (endpoint, id) = (endpoint.to_string(), id.to_string());
        let found = tokio::task::spawn_blocking(move || {
            Some(match endpoint.as_str() {
                "getSong" => Found::Answer(ok("song", &upstream.library_song(&id)?)),
                "getCoverArt" => {
                    let picture = upstream.library_cover(&id)?;
                    let png = picture.starts_with(b"\x89PNG");
                    let mime = if png { "image/png" } else { "image/jpeg" };
                    Found::Answer(answer(StatusCode::OK, mime, Bytes::from(picture)))
                }
                "getLyricsBySongId" => {
                    let list =
                        serde_json::json!({ "structuredLyrics": upstream.library_lyrics(&id)? });
                    Found::Answer(ok("lyricsList", &list))
                }
                _ => Found::File(upstream.library_song(&id)?, upstream.library_file(&id)?),
            })
        })
        .await
        .map_err(|_| Refused::Status(StatusCode::INTERNAL_SERVER_ERROR))?
        .ok_or_else(|| Refused::Subsonic(70, "not in the phone's library".into()))?;
        match found {
            Found::Answer(response) => Ok(response),
            Found::File(song, file) => {
                send_file(tokio::fs::File::from_std(file.map_err(gone)?), &song, range).await
            }
        }
    }
}

/// What the phone's library has for a request.
enum Found {
    Answer(Response<Body>),
    File(Child, std::io::Result<std::fs::File>),
}

/// A song's file that cannot be read.
fn gone(e: std::io::Error) -> Refused {
    tracing::debug!("relay: a song's file: {e}");
    Refused::Status(StatusCode::NOT_FOUND)
}

/// A Subsonic answer with `value` as `name`.
fn ok(name: &str, value: &impl Serialize) -> Response<Body> {
    let body = serde_json::json!({
        "subsonic-response": {
            "status": "ok",
            "version": infrasonic_subsonic::API_VERSION,
            name: value,
        }
    });
    answer(
        StatusCode::OK,
        "application/json",
        Bytes::from(body.to_string()),
    )
}

/// A song's file, whole or the one range asked for, chunk by chunk as the TV reads.
async fn send_file(
    mut file: tokio::fs::File,
    song: &Child,
    range: Option<&str>,
) -> Result<Response<Body>, Refused> {
    use tokio::io::{AsyncReadExt as _, AsyncSeekExt as _};
    let len = file.metadata().await.map_err(gone)?.len();
    let content_type = song
        .content_type
        .as_deref()
        .unwrap_or("application/octet-stream");
    let mut response = Response::builder()
        .header(header::CONTENT_TYPE, content_type)
        .header(header::ACCEPT_RANGES, "bytes");
    let (first, count) = match range.and_then(|r| byte_range(r, len)) {
        None => (0, len),
        Some(Ok((first, last))) => {
            response = response
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_RANGE, format!("bytes {first}-{last}/{len}"));
            (first, last - first + 1)
        }
        Some(Err(())) => {
            return Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{len}"))
                .body(
                    Full::new(Bytes::new())
                        .map_err(|e| match e {})
                        .boxed_unsync(),
                )
                .map_err(|_| Refused::Status(StatusCode::INTERNAL_SERVER_ERROR));
        }
    };
    file.seek(std::io::SeekFrom::Start(first))
        .await
        .map_err(gone)?;
    let chunks = futures::stream::try_unfold(file.take(count), |mut f| async move {
        let mut chunk = vec![0; limits::RELAY_CHUNK];
        let n = f.read(&mut chunk).await?;
        chunk.truncate(n);
        Ok::<_, std::io::Error>((n > 0).then(|| (Frame::data(Bytes::from(chunk)), f)))
    });
    response
        .header(header::CONTENT_LENGTH, count)
        .body(StreamBody::new(chunks.map_err(BoxError::from)).boxed_unsync())
        .map_err(|_| Refused::Status(StatusCode::INTERNAL_SERVER_ERROR))
}

/// The one range of a `Range` header in a file of `len` bytes, as first and last byte.
/// `None` where it asks for no range or several (the whole file then), `Err` for one that
/// lies beyond the file.
pub fn byte_range(header: &str, len: u64) -> Option<Result<(u64, u64), ()>> {
    let (from, to) = header.strip_prefix("bytes=")?.trim().split_once('-')?;
    if to.contains(',') {
        return None;
    }
    let last = len.checked_sub(1);
    let (first, last) = match (from.trim(), to.trim()) {
        // The last bytes.
        ("", n) => match n.parse::<u64>().ok()? {
            0 => return Some(Err(())),
            n => (len.saturating_sub(n), last?),
        },
        (a, "") => (a.parse().ok()?, last?),
        (a, b) => (a.parse().ok()?, b.parse::<u64>().ok()?.min(last?)),
    };
    Some(if first <= last {
        Ok((first, last))
    } else {
        Err(())
    })
}

/// A form body, at most [`limits::RELAY_FORM`] bytes, sent within [`limits::HANDSHAKE_TIME`].
async fn read_form(body: Incoming) -> Result<Bytes, Refused> {
    let read = Limited::new(body, limits::RELAY_FORM).collect();
    match timeout(limits::HANDSHAKE_TIME, read).await {
        Ok(Ok(body)) => Ok(body.to_bytes()),
        Ok(Err(_)) => Err(Refused::Status(StatusCode::PAYLOAD_TOO_LARGE)),
        Err(_) => Err(Refused::Status(StatusCode::REQUEST_TIMEOUT)),
    }
}

fn parse(query: &[u8]) -> Vec<(String, String)> {
    url::form_urlencoded::parse(query).into_owned().collect()
}

fn answer(status: StatusCode, content_type: &str, body: Bytes) -> Response<Body> {
    let mut response = Response::new(Full::new(body).map_err(|e| match e {}).boxed_unsync());
    *response.status_mut() = status;
    if let Ok(value) = content_type.parse() {
        response.headers_mut().insert(header::CONTENT_TYPE, value);
    }
    response
}

/// A Subsonic error, as a server sends it.
fn subsonic_error(code: u32, message: &str) -> Response<Body> {
    let body = serde_json::json!({
        "subsonic-response": {
            "status": "failed",
            "version": infrasonic_subsonic::API_VERSION,
            "error": { "code": code, "message": message },
        }
    });
    answer(
        StatusCode::OK,
        "application/json",
        Bytes::from(body.to_string()),
    )
}

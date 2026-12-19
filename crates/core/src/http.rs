// SPDX-License-Identifier: GPL-3.0-only
//! Streams tracks from the Subsonic server into the engine.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use infrasonic_engine::source::{LiveWriter, StreamWriter, live_pair, stream_pair};
use infrasonic_engine::{Error as EngineError, MediaSource, SourceProvider, Track};
use infrasonic_subsonic::{Client, StreamOptions};
use parking_lot::RwLock;

use crate::cache::{AudioCache, CacheWriter};

/// Opens tracks via the Subsonic `stream` endpoint. Downloads run on a Tokio runtime and feed
/// the cache file the engine reads from, or a [`stream_pair`] in memory where there is no cache,
/// so the engine can start decoding while the file is still arriving.
#[derive(Debug, Clone)]
pub struct HttpSourceProvider {
    client: Client,
    http: reqwest::Client,
    handle: tokio::runtime::Handle,
    options: Arc<RwLock<StreamOptions>>,
    /// Options for pinned songs; `None` uses `options`.
    pin_options: Arc<RwLock<Option<StreamOptions>>>,
    cache: Arc<RwLock<Option<Arc<AudioCache>>>>,
    /// Bumped for each prefetch chain; an older chain stops when it sees a newer one.
    chain: Arc<AtomicU64>,
    /// Songs downloading for playback now (streamed or prefetched); pins wait for them.
    playing: Arc<AtomicUsize>,
    local: Arc<RwLock<Option<Arc<dyn LocalFiles>>>>,
}

/// Opens the songs of the local library ([`crate::is_local`]) for playback.
pub trait LocalFiles: Send + Sync + std::fmt::Debug {
    fn open(&self, id: &str) -> std::io::Result<Box<dyn MediaSource>>;

    /// On a TV, the relay of the paired phone `phone`, which serves the songs of its local
    /// library ([`crate::on_phone`]).
    fn phone(&self, _phone: &str) -> Option<Client> {
        None
    }
}

/// Cache variant name for stream options: the original file or a transcoding.
pub fn variant(o: &StreamOptions) -> String {
    match o.max_bit_rate.filter(|b| *b > 0) {
        Some(b) => format!("{}-{b}", o.format.as_deref().unwrap_or("default")),
        None => "raw".into(),
    }
}

impl HttpSourceProvider {
    /// Create a provider that spawns downloads on `handle`.
    pub fn new(client: Client, handle: tokio::runtime::Handle, options: StreamOptions) -> Self {
        let http = client.stream_http().clone();
        Self {
            client,
            http,
            handle,
            options: Arc::new(RwLock::new(options)),
            pin_options: Arc::new(RwLock::new(None)),
            cache: Arc::new(RwLock::new(None)),
            chain: Arc::new(AtomicU64::new(0)),
            playing: Arc::new(AtomicUsize::new(0)),
            local: Arc::new(RwLock::new(None)),
        }
    }

    /// Where songs of the local library come from.
    pub fn set_local_files(&self, local: Option<Arc<dyn LocalFiles>>) {
        *self.local.write() = local;
    }

    /// Use a disk cache (and pinned songs) for tracks opened from now on.
    pub fn set_cache(&self, cache: Option<Arc<AudioCache>>) {
        *self.cache.write() = cache;
    }

    pub fn cache(&self) -> Option<Arc<AudioCache>> {
        self.cache.read().clone()
    }

    /// Download songs into the cache without playing them, one after the other, once
    /// `playing` is cached and no other song is downloading. Prefetching thus never competes
    /// with playback for the connection, which other players may share. `ids` is asked for
    /// the songs at that point; a later call replaces the chain; cached songs are skipped.
    pub fn prefetch(&self, playing: &str, ids: impl FnOnce() -> Vec<String> + Send + 'static) {
        let Some(cache) = self.cache() else {
            return;
        };
        let generation = self.chain.fetch_add(1, Ordering::SeqCst) + 1;
        let this = self.clone();
        let playing = playing.to_string();
        self.handle.spawn(async move {
            let current = || this.chain.load(Ordering::SeqCst) == generation;
            let idle = |wait_for: Option<&str>| {
                let v = variant(&this.options.read());
                wait_for.is_none_or(|p| cache.contains(p, &v)) && cache.downloads() == 0
            };
            let mut wait_for = Some(playing.as_str()).filter(|id| crate::on_server(id));
            let mut ids = Some(ids);
            let mut list = Vec::new();
            loop {
                while !idle(wait_for) {
                    if !current() {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                if !current() {
                    return;
                }
                wait_for = None;
                if let Some(ids) = ids.take() {
                    list = ids();
                    list.reverse();
                }
                let Some(id) = list.pop() else {
                    return;
                };
                if !crate::on_server(&id) {
                    continue;
                }
                let opts = this.options.read().clone();
                let v = variant(&opts);
                if cache.contains(&id, &v) {
                    continue;
                }
                let Some(w) = cache.begin(&id, &v, false) else {
                    continue;
                };
                let url = this.client.stream_url(&id, &opts);
                let _playing = Playing::new(&this.playing);
                if let Err(e) = download_file(&this.http, &url, w, || false).await {
                    tracing::debug!("background download failed: {e}");
                }
            }
        });
    }

    /// Download a song into the pinned store. Resolves when the file is in place; dropping the
    /// future stops the download. Playback goes first: while a song is streamed or prefetched,
    /// the download waits.
    pub async fn pin(&self, id: &str) -> Result<(), Failure> {
        let cache = self
            .cache()
            .ok_or_else(|| Failure::Final("no song store configured".into()))?;
        if cache.lookup(id, "pinned").is_some() {
            return Ok(());
        }
        let w = cache
            .begin(id, "pinned", true)
            .ok_or_else(|| Failure::Final("already downloading".into()))?;
        let opts = self.pin_options.read().clone();
        let opts = opts.unwrap_or_else(|| self.options.read().clone());
        let playing = self.playing.clone();
        let hold = move || playing.load(Ordering::SeqCst) > 0;
        download_file(&self.http, &self.client.stream_url(id, &opts), w, hold).await
    }

    /// Bit rate / format for songs pinned from now on (`None`: same as streaming).
    pub fn set_pin_options(&self, options: Option<StreamOptions>) {
        *self.pin_options.write() = options;
    }

    /// Change bit rate / format for tracks opened from now on.
    pub fn set_options(&self, options: StreamOptions) {
        *self.options.write() = options;
    }

    /// The options of songs opened and pinned from now on.
    #[cfg(test)]
    pub(crate) fn options(&self) -> (StreamOptions, Option<StreamOptions>) {
        (self.options.read().clone(), self.pin_options.read().clone())
    }

    /// The file the song `id` would play from without the server: pinned, or cached as
    /// streamed now.
    pub fn local_file(&self, id: &str) -> Option<std::path::PathBuf> {
        let v = variant(&self.options.read());
        self.cache()?.lookup(id, &v)
    }
}

impl SourceProvider for HttpSourceProvider {
    fn open(&self, track: &Track) -> Result<Box<dyn MediaSource>, EngineError> {
        if crate::is_local(&track.id) {
            let local = self.local.read().clone();
            let local = local.ok_or_else(|| EngineError::Source("no local library".into()))?;
            if let Some((id, phone)) = crate::phone_item(&track.id)
                && let Some(relay) = local.phone(phone)
            {
                // The file as it is, never kept here.
                let url = relay.stream_url(id, &StreamOptions::default());
                return Ok(self.stream(relay.stream_http().clone(), url, None));
            }
            return local
                .open(&track.id)
                .map_err(|e| EngineError::Source(format!("cannot open {}: {e}", track.title)));
        }
        if let Some(url) = crate::radio_url(&track.id) {
            let url = url::Url::parse(url)
                .map_err(|e| EngineError::Source(format!("no station at {url}: {e}")))?;
            // A station's address comes from the server or the user: nothing but the web.
            if !matches!(url.scheme(), "http" | "https") {
                return Err(EngineError::Source(format!(
                    "no station at {url}: only http and https"
                )));
            }
            return Ok(self.live(url));
        }
        let opts = self.options.read().clone();
        let v = variant(&opts);
        let cache = self.cache();
        if let Some(c) = &cache
            && let Some(path) = c.lookup(&track.id, &v)
        {
            match std::fs::File::open(&path) {
                Ok(f) => {
                    tracing::debug!("playing {} from {}", track.id, path.display());
                    return Ok(Box::new(f));
                }
                Err(e) => tracing::warn!("cannot open {}: {e}", path.display()),
            }
        }
        let url = self.client.stream_url(&track.id, &opts);
        let tee = cache.and_then(|c| c.begin(&track.id, &v, false));
        Ok(self.stream(self.http.clone(), url, tee))
    }
}

impl HttpSourceProvider {
    /// Play `url` while it downloads: from the cache file `tee` as it grows, if given, else
    /// from memory.
    fn stream(
        &self,
        http: reqwest::Client,
        url: url::Url,
        mut tee: Option<CacheWriter>,
    ) -> Box<dyn MediaSource> {
        let (writer, reader) = match tee.as_mut().and_then(CacheWriter::stream) {
            Some(pair) => pair,
            None => {
                tee = None;
                stream_pair(None)
            }
        };
        let playing = Playing::new(&self.playing);
        self.handle.spawn(async move {
            let _playing = playing;
            download(http, url, writer, tee).await;
        });
        Box::new(reader)
    }
}

impl HttpSourceProvider {
    /// Play the station at `url` as it streams, keeping only what is not heard yet. A station is
    /// on a host of its own, so it goes through a client of its own, without the server's
    /// certificate pin.
    fn live(&self, url: url::Url) -> Box<dyn MediaSource> {
        let (writer, reader) = live_pair();
        self.handle.spawn(async move {
            if let Err(e) = listen(url, &writer).await {
                tracing::warn!("the station stopped: {e}");
                writer.fail(e);
            }
        });
        Box::new(reader)
    }
}

/// Hand what the station sends to `writer` until it ends or nobody listens.
async fn listen(url: url::Url, writer: &LiveWriter) -> Result<(), String> {
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(20))
        .user_agent(concat!("infrasonic/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let mut resp = http
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.without_url().to_string())?;
    while let Some(bytes) = resp
        .chunk()
        .await
        .map_err(|e| e.without_url().to_string())?
    {
        while writer.is_full() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if !writer.push(&bytes) {
            break;
        }
    }
    Ok(())
}

/// Counts a download for playback while it runs.
struct Playing(Arc<AtomicUsize>);

impl Playing {
    fn new(count: &Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count.clone())
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// How long a download keeps trying while no data arrives (mobile links drop and come back).
const GIVE_UP_AFTER: Duration = Duration::from_secs(120);
const FIRST_RETRY: Duration = Duration::from_millis(500);
const MAX_RETRY: Duration = Duration::from_secs(10);

/// Why a request or a download did not deliver audio.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// Worth trying again: the network, a timeout or the server for a moment.
    #[error("{0}")]
    Again(String),
    /// The server refused (wrong song, no permission, an error document), or the song could
    /// not be stored.
    #[error("{0}")]
    Final(String),
}

/// Start a stream request from byte `offset` on. Returns the response and how many bytes of
/// it to drop because the server ignored the range and starts from the beginning; `None` when
/// there is nothing after `offset`. Subsonic reports errors as a JSON or XML document instead
/// of audio.
async fn request(
    http: &reqwest::Client,
    url: &url::Url,
    offset: u64,
) -> Result<Option<(reqwest::Response, u64)>, Failure> {
    let mut req = http.get(url.clone());
    if offset > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={offset}-"));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| Failure::Again(format!("stream request failed: {}", e.without_url())))?;
    let status = resp.status();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && offset > 0 {
        return Ok(None);
    }
    if !status.is_success() {
        let msg = format!("stream request failed: HTTP {status}");
        let again = status.is_server_error()
            || status == reqwest::StatusCode::REQUEST_TIMEOUT
            || status == reqwest::StatusCode::TOO_MANY_REQUESTS;
        return Err(if again {
            Failure::Again(msg)
        } else {
            Failure::Final(msg)
        });
    }
    let is_doc = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("json") || v.contains("xml"));
    if is_doc {
        // An error document is small; a server that sends more is not believed.
        let body = infrasonic_subsonic::read_body(resp, "stream", 1024 * 1024)
            .await
            .unwrap_or_default();
        return Err(Failure::Final(
            match infrasonic_subsonic::parse_response::<()>("stream", &body, &[], false) {
                Err(e) => e.to_string(),
                Ok(_) => "server sent a document instead of audio".to_string(),
            },
        ));
    }
    let skip = if status == reqwest::StatusCode::PARTIAL_CONTENT {
        0
    } else {
        offset
    };
    Ok(Some((resp, skip)))
}

/// How a download ended.
enum Fetched {
    /// All of it arrived; the length the server announced first, if any.
    Complete(Option<u64>),
    /// `on_data` or `cancelled` asked to stop.
    Stopped,
}

/// Download `url`, going on with a range request where the connection broke. `on_len` hears
/// the total length once it is known, `on_data` gets every byte once and in order and returns
/// false to stop. While `hold` says so, nothing is asked or read (a connection that times out
/// meanwhile goes on with a range). Gives up after [`GIVE_UP_AFTER`] without progress
/// ([`Failure::Again`]) or on a refusal.
async fn fetch(
    http: &reqwest::Client,
    url: &url::Url,
    mut on_len: impl FnMut(u64),
    mut on_data: impl FnMut(&[u8]) -> bool,
    cancelled: impl Fn() -> bool,
    hold: impl Fn() -> bool,
) -> Result<Fetched, Failure> {
    let mut received = 0u64;
    let mut total = None;
    let mut delay = FIRST_RETRY;
    let mut progress = tokio::time::Instant::now();
    loop {
        if wait_while(&hold).await {
            progress = tokio::time::Instant::now();
        }
        let error = match request(http, url, received).await {
            Ok(None) => return Ok(Fetched::Complete(total)),
            Err(Failure::Again(e)) => e,
            Err(e) => return Err(e),
            Ok(Some((mut resp, mut skip))) => {
                // A later answer corrects the length an earlier one estimated.
                if let Some(len) = resp.content_length().map(|l| l + received - skip)
                    && total != Some(len)
                {
                    total = Some(len);
                    on_len(len);
                }
                loop {
                    if wait_while(&hold).await {
                        progress = tokio::time::Instant::now();
                    }
                    match resp.chunk().await {
                        Ok(Some(bytes)) => {
                            let drop = skip.min(bytes.len() as u64);
                            skip -= drop;
                            let bytes = &bytes[drop as usize..];
                            if bytes.is_empty() {
                                continue;
                            }
                            received += bytes.len() as u64;
                            progress = tokio::time::Instant::now();
                            delay = FIRST_RETRY;
                            if !on_data(bytes) {
                                return Ok(Fetched::Stopped);
                            }
                        }
                        Ok(None) => return Ok(Fetched::Complete(total)),
                        Err(e) => break format!("download interrupted: {}", e.without_url()),
                    }
                }
            }
        };
        if progress.elapsed() > GIVE_UP_AFTER {
            return Err(Failure::Again(error));
        }
        tracing::debug!("{error}; trying again in {delay:?} from byte {received}");
        tokio::time::sleep(delay).await;
        if cancelled() {
            return Ok(Fetched::Stopped);
        }
        delay = (delay * 2).min(MAX_RETRY);
    }
}

/// Wait while `hold()` is true; returns whether it was.
async fn wait_while(hold: &impl Fn() -> bool) -> bool {
    let mut waited = false;
    while hold() {
        waited = true;
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    waited
}

/// Download straight into the cache or the pinned store, waiting while `hold` says so.
async fn download_file(
    http: &reqwest::Client,
    url: &url::Url,
    mut file: CacheWriter,
    hold: impl Fn() -> bool,
) -> Result<(), Failure> {
    let fetched = fetch(http, url, |_| {}, |bytes| file.write(bytes), || false, hold).await?;
    // Only the file stops it: a write failed or the song is too large.
    let Fetched::Complete(len) = fetched else {
        return Err(Failure::Final("could not store the song".into()));
    };
    file.commit(len)
        .map(|_| ())
        .ok_or_else(|| Failure::Final("could not store the song".into()))
}

/// Download `url` into `writer`; `tee` is the cache file `writer` writes, kept once complete.
async fn download(
    http: reqwest::Client,
    url: url::Url,
    writer: StreamWriter,
    tee: Option<CacheWriter>,
) {
    let fetched = fetch(
        &http,
        &url,
        |len| writer.set_len(len),
        |bytes| writer.push(bytes),
        || writer.is_cancelled(),
        || false,
    )
    .await;
    match fetched {
        Ok(Fetched::Complete(len)) => {
            // Without a length from the server, all that arrived must be in the file.
            let len = len.unwrap_or(writer.len() as u64);
            writer.finish();
            if let Some(t) = tee {
                t.commit(Some(len));
            }
        }
        // The reader is gone, or the song outgrew the stream (the reader hears why).
        Ok(Fetched::Stopped) => tracing::debug!("stopping the download"),
        Err(e) => writer.fail(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// A server for `body` whose first answer breaks off after `cut` bytes, announcing
    /// `estimate` bytes if given. Later answers honor a range request if `ranges`, else send
    /// everything again. Records the ranges asked.
    async fn flaky_server(
        body: Vec<u8>,
        cut: usize,
        ranges: bool,
        estimate: Option<usize>,
    ) -> (url::Url, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        tokio::spawn(async move {
            let mut first = true;
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let mut req = vec![0u8; 4096];
                let n = sock.read(&mut req).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&req[..n]).to_lowercase();
                let from = req
                    .lines()
                    .find_map(|l| l.strip_prefix("range: bytes="))
                    .and_then(|r| r.trim_end_matches('-').trim().parse::<usize>().ok());
                log.lock()
                    .unwrap()
                    .push(from.map(|f| f.to_string()).unwrap_or_default());
                let (status, part) = match from {
                    Some(f) if ranges => ("206 Partial Content", &body[f..]),
                    _ => ("200 OK", &body[..]),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: audio/flac\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    estimate.filter(|_| first).unwrap_or(part.len())
                );
                let _ = sock.write_all(head.as_bytes()).await;
                let send = if first { &part[..cut] } else { part };
                first = false;
                let _ = sock.write_all(send).await;
                let _ = sock.shutdown().await;
            }
        });
        (
            url::Url::parse(&format!("http://{addr}/stream")).unwrap(),
            asked,
        )
    }

    async fn get(url: &url::Url) -> (Result<Fetched, Failure>, Vec<u8>, Option<u64>) {
        infrasonic_subsonic::ensure_crypto_provider();
        let http = reqwest::Client::new();
        let mut got = Vec::new();
        let mut len = None;
        let r = fetch(
            &http,
            url,
            |l| len = Some(l),
            |b| {
                got.extend_from_slice(b);
                true
            },
            || false,
            || false,
        )
        .await;
        (r, got, len)
    }

    fn body() -> Vec<u8> {
        (0..200_000u32).map(|i| (i % 251) as u8).collect()
    }

    #[tokio::test]
    async fn broken_download_goes_on_with_a_range() {
        let (url, asked) = flaky_server(body(), 70_000, true, None).await;
        let (r, got, len) = get(&url).await;
        assert!(matches!(r, Ok(Fetched::Complete(Some(200_000)))));
        assert_eq!(len, Some(200_000));
        assert!(got == body(), "got {} bytes, not the same", got.len());
        let asked = asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0], "");
        assert!(asked[1].parse::<usize>().unwrap() > 0);
    }

    #[tokio::test]
    async fn a_wrong_estimate_is_corrected_by_the_next_answer() {
        // Navidrome announces an estimate for a transcoding and breaks off where it ends.
        let (url, asked) = flaky_server(body(), 70_000, true, Some(150_000)).await;
        let (r, got, len) = get(&url).await;
        assert!(matches!(r, Ok(Fetched::Complete(Some(200_000)))));
        assert_eq!(len, Some(200_000));
        assert!(got == body(), "got {} bytes, not the same", got.len());
        assert_eq!(asked.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn server_without_ranges_is_read_again_from_the_start() {
        let (url, _) = flaky_server(body(), 70_000, false, None).await;
        let (r, got, _) = get(&url).await;
        assert!(matches!(r, Ok(Fetched::Complete(_))));
        assert!(got == body(), "got {} bytes, not the same", got.len());
    }

    #[tokio::test]
    async fn held_download_waits_between_chunks() {
        let (url, _) = flaky_server(body(), 200_000, true, None).await;
        let hold = Arc::new(AtomicBool::new(false));
        let (held, got) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let task = tokio::spawn({
            let (hold, held, got) = (hold.clone(), held.clone(), got.clone());
            async move {
                let http = reqwest::Client::new();
                fetch(
                    &http,
                    &url,
                    |_| {},
                    // Playback starts after the first chunk.
                    |b| {
                        if got.fetch_add(b.len(), Ordering::SeqCst) == 0 {
                            hold.store(true, Ordering::SeqCst);
                        }
                        true
                    },
                    || false,
                    || {
                        let h = hold.load(Ordering::SeqCst);
                        if h {
                            held.fetch_add(1, Ordering::SeqCst);
                        }
                        h
                    },
                )
                .await
            }
        });
        while held.load(Ordering::SeqCst) < 1 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let first = got.load(Ordering::SeqCst);
        while held.load(Ordering::SeqCst) < 3 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(got.load(Ordering::SeqCst), first);
        assert!(!task.is_finished());
        hold.store(false, Ordering::SeqCst);
        assert!(matches!(task.await.unwrap(), Ok(Fetched::Complete(_))));
        assert_eq!(got.load(Ordering::SeqCst), 200_000);
    }

    /// A server that answers every song with [`body`], the song "played" slowly, and logs
    /// which song was asked for and when "played" ends.
    async fn song_server() -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        let events = log.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let events = events.clone();
                tokio::spawn(async move {
                    let mut req = vec![0u8; 4096];
                    let n = sock.read(&mut req).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&req[..n]).to_string();
                    let path = req.split_whitespace().nth(1).unwrap_or_default();
                    let url = url::Url::parse(&format!("http://server{path}")).unwrap();
                    let id = url
                        .query_pairs()
                        .find(|(k, _)| k == "id")
                        .map(|(_, v)| v.to_string())
                        .unwrap_or_default();
                    events.lock().unwrap().push(format!("{id} asked"));
                    let body = body();
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: audio/flac\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = sock.write_all(head.as_bytes()).await;
                    let parts = if id == "played" { 20 } else { 1 };
                    for (i, part) in body.chunks(body.len() / parts).enumerate() {
                        if i + 1 == parts {
                            events.lock().unwrap().push(format!("{id} ends"));
                        } else {
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                        let _ = sock.write_all(part).await;
                    }
                    let _ = sock.shutdown().await;
                });
            }
        });
        (format!("http://{addr}/"), log)
    }

    #[tokio::test]
    async fn pins_make_way_for_a_song_streamed() {
        let (base, log) = song_server().await;
        let auth = infrasonic_subsonic::Auth::ApiKey { key: "k".into() };
        let client = Client::builder(&base, auth).build().unwrap();
        let provider = HttpSourceProvider::new(
            client,
            tokio::runtime::Handle::current(),
            StreamOptions::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        let cache = Arc::new(AudioCache::new(dir.path(), dir.path(), "server", 0));
        provider.set_cache(Some(cache.clone()));
        let track = Track {
            id: "played".into(),
            ..Track::default()
        };
        let playing = provider.open(&track).unwrap();
        provider.pin("pinned").await.unwrap();
        drop(playing);
        assert_eq!(
            *log.lock().unwrap(),
            ["played asked", "played ends", "pinned asked", "pinned ends"]
        );
        assert!(cache.lookup("pinned", "pinned").is_some());
    }

    /// A provider with a cache in `dir` for a server that sends the first 100 000 bytes of
    /// [`body`] for the song "played", and the rest once the returned sender says so; the song
    /// opened, and its first 100 000 bytes read.
    async fn half_played(
        dir: &std::path::Path,
    ) -> (
        Arc<AudioCache>,
        tokio::sync::oneshot::Sender<()>,
        Vec<u8>,
        Box<dyn MediaSource>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let (go, wait) = tokio::sync::oneshot::channel::<()>();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut req = vec![0u8; 4096];
            let _ = sock.read(&mut req).await;
            let body = body();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: audio/flac\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            sock.write_all(head.as_bytes()).await.unwrap();
            sock.write_all(&body[..100_000]).await.unwrap();
            let _ = wait.await;
            sock.write_all(&body[100_000..]).await.unwrap();
            let _ = sock.shutdown().await;
        });
        let auth = infrasonic_subsonic::Auth::ApiKey { key: "k".into() };
        let client = Client::builder(&base, auth).build().unwrap();
        let provider = HttpSourceProvider::new(
            client,
            tokio::runtime::Handle::current(),
            StreamOptions::default(),
        );
        let cache = Arc::new(AudioCache::new(dir, dir, "server", 1 << 30));
        provider.set_cache(Some(cache.clone()));
        let track = Track {
            id: "played".into(),
            ..Track::default()
        };
        let mut reader = provider.open(&track).unwrap();
        let (first, reader) = tokio::task::spawn_blocking(move || {
            let mut first = vec![0u8; 100_000];
            std::io::Read::read_exact(&mut reader, &mut first).map(|()| (first, reader))
        })
        .await
        .unwrap()
        .unwrap();
        assert!(first == body()[..100_000]);
        (cache, go, first, reader)
    }

    async fn read_rest(mut reader: Box<dyn MediaSource>) -> Vec<u8> {
        tokio::task::spawn_blocking(move || {
            let mut rest = Vec::new();
            std::io::Read::read_to_end(&mut reader, &mut rest).map(|_| rest)
        })
        .await
        .unwrap()
        .unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_song_streamed_with_a_cache_plays_from_the_growing_file() {
        let dir = tempfile::tempdir().unwrap();
        let (cache, go, first, reader) = half_played(dir.path()).await;
        // What was heard is in the file the download writes, not only in memory.
        let part = std::fs::read_dir(dir.path().join("audio/server"))
            .unwrap()
            .filter_map(Result::ok)
            .find(|e| e.file_name().to_string_lossy().ends_with(".part"))
            .expect("the file being written");
        assert!(std::fs::read(part.path()).unwrap() == first);
        go.send(()).unwrap();
        let rest = read_rest(reader).await;
        assert!([first, rest].concat() == body());
        let mut cached = None;
        for _ in 0..500 {
            cached = cache.lookup("played", "raw");
            if cached.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(std::fs::read(cached.expect("cached")).unwrap() == body());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_song_plays_on_when_the_cache_is_turned_off_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let (cache, go, first, reader) = half_played(dir.path()).await;
        cache.set_max_bytes(0);
        go.send(()).unwrap();
        let rest = read_rest(reader).await;
        assert!([first, rest].concat() == body());
        // Committed and evicted at once, or not kept: no song and no partial file stays.
        for _ in 0..500 {
            if cache.usage().files == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(cache.usage().files, 0);
        assert!(cache.lookup("played", "raw").is_none());
    }

    #[tokio::test]
    async fn refusal_is_not_tried_again() {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::any())
            .respond_with(wiremock::ResponseTemplate::new(404))
            .expect(1)
            .mount(&server)
            .await;
        let url = url::Url::parse(&server.uri()).unwrap();
        let (r, _, _) = get(&url).await;
        assert!(matches!(r, Err(Failure::Final(e)) if e.contains("404")));
    }

    #[tokio::test]
    async fn server_error_is_tried_again() {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::any())
            .respond_with(wiremock::ResponseTemplate::new(503))
            .up_to_n_times(2)
            .mount(&server)
            .await;
        wiremock::Mock::given(wiremock::matchers::any())
            .respond_with(
                wiremock::ResponseTemplate::new(200)
                    .insert_header("content-type", "audio/mpeg")
                    .set_body_bytes(vec![1u8; 1000]),
            )
            .mount(&server)
            .await;
        let url = url::Url::parse(&server.uri()).unwrap();
        let (r, got, _) = get(&url).await;
        assert!(matches!(r, Ok(Fetched::Complete(Some(1000)))));
        assert_eq!(got.len(), 1000);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_station_plays_from_where_it_streams_and_is_not_kept() {
        let station = wiremock::MockServer::start().await;
        let sound = vec![3u8; 3 * infrasonic_engine::source::LIVE_BYTES];
        wiremock::Mock::given(wiremock::matchers::path("/live"))
            .respond_with(wiremock::ResponseTemplate::new(200).set_body_bytes(sound.clone()))
            .mount(&station)
            .await;
        let auth = infrasonic_subsonic::Auth::ApiKey { key: "k".into() };
        let client = Client::builder("http://music.invalid", auth)
            .build()
            .unwrap();
        let provider = HttpSourceProvider::new(
            client,
            tokio::runtime::Handle::current(),
            StreamOptions::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        let cache = Arc::new(AudioCache::new(dir.path(), dir.path(), "server", 1 << 30));
        provider.set_cache(Some(cache.clone()));
        let track = Track {
            id: format!("{}{}/live", crate::RADIO_PREFIX, station.uri()),
            ..Track::default()
        };
        let mut reader = provider.open(&track).unwrap();
        assert!(!reader.is_seekable() && reader.byte_len().is_none());
        let heard = tokio::task::spawn_blocking(move || {
            let mut heard = Vec::new();
            std::io::Read::read_to_end(&mut reader, &mut heard).map(|_| heard)
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(heard, sound);
        assert!(cache.lookup(&track.id, "raw").is_none());
        assert!(!crate::on_server(&track.id) && crate::on_server("song-1"));
        assert!(!crate::on_server("local:1"));
        // Nothing but the web: no file, no other scheme.
        for url in ["file:///etc/passwd", "ftp://music.home/x", "data:,x"] {
            let track = Track {
                id: format!("{}{url}", crate::RADIO_PREFIX),
                ..Track::default()
            };
            assert!(provider.open(&track).is_err(), "{url}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_converted_song_streamed_is_played_and_cached_whole() {
        // Navidrome: with an estimated length the conversion ends where the estimate does.
        let server = wiremock::MockServer::start().await;
        let song = vec![7u8; 50_000];
        wiremock::Mock::given(wiremock::matchers::query_param(
            "estimateContentLength",
            "true",
        ))
        .respond_with(
            wiremock::ResponseTemplate::new(200)
                .insert_header("content-type", "audio/ogg")
                .set_body_bytes(song[..40_000].to_vec()),
        )
        .mount(&server)
        .await;
        wiremock::Mock::given(wiremock::matchers::any())
            .respond_with(
                wiremock::ResponseTemplate::new(200)
                    .insert_header("content-type", "audio/ogg")
                    .set_body_bytes(song.clone()),
            )
            .mount(&server)
            .await;
        let auth = infrasonic_subsonic::Auth::ApiKey { key: "k".into() };
        let client = Client::builder(&server.uri(), auth).build().unwrap();
        let options = StreamOptions {
            max_bit_rate: Some(192),
            format: Some("opus".into()),
            ..StreamOptions::default()
        };
        let provider =
            HttpSourceProvider::new(client, tokio::runtime::Handle::current(), options.clone());
        let dir = tempfile::tempdir().unwrap();
        let cache = Arc::new(AudioCache::new(dir.path(), dir.path(), "server", 1 << 20));
        provider.set_cache(Some(cache.clone()));
        let track = Track {
            id: "converted".into(),
            ..Track::default()
        };
        let mut reader = provider.open(&track).unwrap();
        let played = tokio::task::spawn_blocking(move || {
            let mut played = Vec::new();
            std::io::Read::read_to_end(&mut reader, &mut played).map(|_| played)
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(played.len(), song.len());
        let mut cached = None;
        for _ in 0..500 {
            cached = cache.lookup("converted", &variant(&options));
            if cached.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let cached = cached.expect("cached");
        assert_eq!(std::fs::read(cached).unwrap(), song);
    }
}

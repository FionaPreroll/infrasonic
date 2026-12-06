// SPDX-License-Identifier: GPL-3.0-only
//! Plays waiting to be submitted ([redb](https://docs.rs/redb)): a play is kept on disk until
//! the server took it, so that none is lost while the server cannot be reached. They go to the
//! server in the order they were played, each with the time it started.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::Duration;

use infrasonic_subsonic::{Client, Error};
use parking_lot::Mutex;
use redb::TableDefinition;
use redb::{Database, ReadableDatabase as _, ReadableTable as _, ReadableTableMetadata as _};
use tokio::sync::mpsc;

use crate::session::SessionEvent;

/// Order number → start time in milliseconds since 1970 (8 bytes, little endian) and song id.
const PENDING: TableDefinition<u64, &[u8]> = TableDefinition::new("pending");
/// The most plays kept; beyond it the oldest go.
pub const MAX_PENDING: u64 = 100_000;
/// The longest song id kept, in bytes.
const MAX_ID: usize = 1024;
/// Plays read from disk for one round of submitting.
const BATCH: usize = 100;
/// Wait before the first retry, doubled after every failed one up to [`MAX_RETRY`].
const FIRST_RETRY: Duration = Duration::from_secs(30);
const MAX_RETRY: Duration = Duration::from_secs(30 * 60);

/// A play waiting to be submitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    seq: u64,
    pub id: String,
    pub time_ms: u64,
}

/// The plays of one server waiting to be submitted.
#[derive(Debug)]
pub struct ScrobbleStore {
    db: Database,
}

/// Stores open in this process: a database file can be opened only once, and an old session
/// may still hold it while the next one starts.
static OPEN: Mutex<Vec<(PathBuf, Weak<ScrobbleStore>)>> = parking_lot::const_mutex(Vec::new());

fn db_err<E: Into<redb::Error>>(e: E) -> std::io::Error {
    std::io::Error::other(e.into().to_string())
}

impl ScrobbleStore {
    /// The store of `server` (see [`crate::cache::server_key`]) in `<data_root>/scrobbles/`.
    pub fn open(data_root: &Path, server: &str) -> std::io::Result<Arc<Self>> {
        let path = data_root.join("scrobbles").join(format!("{server}.redb"));
        let mut open = OPEN.lock();
        open.retain(|(_, s)| s.strong_count() > 0);
        if let Some(store) = open
            .iter()
            .find(|(p, _)| *p == path)
            .and_then(|(_, s)| s.upgrade())
        {
            return Ok(store);
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let db = Database::create(&path).map_err(db_err)?;
        let txn = db.begin_write().map_err(db_err)?;
        txn.open_table(PENDING).map_err(db_err)?;
        txn.commit().map_err(db_err)?;
        let store = Arc::new(Self { db });
        open.push((path, Arc::downgrade(&store)));
        Ok(store)
    }

    /// Keep a play of the song `id` that started at `time_ms`, after all others.
    pub fn push(&self, id: &str, time_ms: u64) -> std::io::Result<()> {
        if id.len() > MAX_ID {
            tracing::warn!("scrobbles: not keeping a song id of {} bytes", id.len());
            return Ok(());
        }
        let txn = self.db.begin_write().map_err(db_err)?;
        {
            let mut table = txn.open_table(PENDING).map_err(db_err)?;
            let seq = table
                .last()
                .map_err(db_err)?
                .map_or(0, |(k, _)| k.value() + 1);
            let mut value = time_ms.to_le_bytes().to_vec();
            value.extend_from_slice(id.as_bytes());
            table.insert(seq, value.as_slice()).map_err(db_err)?;
            let over = table.len().map_err(db_err)?.saturating_sub(MAX_PENDING);
            for _ in 0..over {
                table.pop_first().map_err(db_err)?;
            }
            if over > 0 {
                tracing::warn!("scrobbles: more than {MAX_PENDING} waiting, dropped the oldest");
            }
        }
        txn.commit().map_err(db_err)
    }

    /// The oldest `n` plays, oldest first.
    pub fn first(&self, n: usize) -> std::io::Result<Vec<Pending>> {
        let txn = self.db.begin_read().map_err(db_err)?;
        let table = txn.open_table(PENDING).map_err(db_err)?;
        let mut out = Vec::new();
        for row in table.iter().map_err(db_err)?.take(n) {
            let (seq, value) = row.map_err(db_err)?;
            let value = value.value();
            let (time, id) = value.split_at(value.len().min(8));
            match (<[u8; 8]>::try_from(time), std::str::from_utf8(id)) {
                (Ok(time), Ok(id)) => out.push(Pending {
                    seq: seq.value(),
                    id: id.to_string(),
                    time_ms: u64::from_le_bytes(time),
                }),
                // Not written by `push`: still removed in order by `remove`.
                _ => out.push(Pending {
                    seq: seq.value(),
                    id: String::new(),
                    time_ms: 0,
                }),
            }
        }
        Ok(out)
    }

    /// Forget a play: it was submitted, or the server refused it.
    pub fn remove(&self, play: &Pending) -> std::io::Result<()> {
        let txn = self.db.begin_write().map_err(db_err)?;
        txn.open_table(PENDING)
            .map_err(db_err)?
            .remove(play.seq)
            .map_err(db_err)?;
        txn.commit().map_err(db_err)
    }

    /// How many plays are waiting.
    pub fn len(&self) -> std::io::Result<u64> {
        let txn = self.db.begin_read().map_err(db_err)?;
        txn.open_table(PENDING)
            .map_err(db_err)?
            .len()
            .map_err(db_err)
    }

    pub fn is_empty(&self) -> std::io::Result<bool> {
        Ok(self.len()? == 0)
    }

    /// How many plays are waiting, in words for the log and the error report.
    pub fn waiting(&self) -> String {
        match self.len() {
            Ok(n) => format!("{n} waiting"),
            Err(e) => format!("unknown how many waiting ({e})"),
        }
    }
}

/// What [`flush`] left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flushed {
    /// Every play was submitted (or refused by the server).
    All,
    /// The server could not be reached: the rest waits for the next try.
    Later,
}

/// Whether the server refused the play itself, so that trying it again does not help: a song
/// it does not know, a missing right. Not reaching it, a failed login or a general error
/// (code 0) can pass.
fn refused(e: &Error) -> bool {
    matches!(e, Error::Api { code, .. } if *code != 0) && !e.is_auth_error()
}

/// Submit the waiting plays of `store` in order, until all are gone or the server cannot be
/// reached. Each submitted play is reported as [`SessionEvent::Scrobbled`]. `report` says
/// whether a failure goes to `events` as an error; without it this is a retry, and plays it
/// submits after all are logged.
pub async fn flush(
    client: &Client,
    store: &ScrobbleStore,
    events: &mpsc::UnboundedSender<SessionEvent>,
    report: bool,
) -> Flushed {
    let mut sent = 0;
    loop {
        let batch = match store.first(BATCH) {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!("scrobbles: reading failed: {e}");
                return Flushed::Later;
            }
        };
        if batch.is_empty() {
            if !report && sent > 0 {
                tracing::info!("scrobbles: the server took {sent} that waited");
            }
            return Flushed::All;
        }
        for play in batch {
            let submitted = !play.id.is_empty()
                && match client.scrobble(&play.id, true, Some(play.time_ms)).await {
                    Ok(()) => true,
                    Err(e) if refused(&e) => {
                        tracing::warn!("scrobbles: server refused {}: {e}", play.id);
                        false
                    }
                    Err(e) => {
                        if report {
                            let _ = events.send(SessionEvent::Error(format!(
                                "scrobble failed, {} to be sent later: {e}",
                                store.waiting()
                            )));
                        }
                        return Flushed::Later;
                    }
                };
            if let Err(e) = store.remove(&play) {
                tracing::warn!("scrobbles: removing failed: {e}");
                return Flushed::Later;
            }
            if submitted {
                sent += 1;
                let _ = events.send(SessionEvent::Scrobbled { id: play.id });
            }
        }
    }
}

/// Submit the plays of the store in `store` whenever `wake` gets a message, and after a
/// failure again with growing pauses. Ends when every sender of `wake` is gone.
pub(crate) async fn run(
    client: Client,
    store: Arc<Mutex<Option<Arc<ScrobbleStore>>>>,
    events: mpsc::UnboundedSender<SessionEvent>,
    mut wake: mpsc::UnboundedReceiver<()>,
) {
    let mut retry: Option<Duration> = None;
    loop {
        let current = store.lock().clone();
        let result = match current {
            Some(s) => flush(&client, &s, &events, retry.is_none()).await,
            None => Flushed::All,
        };
        retry = match result {
            Flushed::All => None,
            Flushed::Later => Some(retry.map_or(FIRST_RETRY, |r| (r * 2).min(MAX_RETRY))),
        };
        let woken = match retry {
            None => wake.recv().await,
            Some(pause) => tokio::select! {
                w = wake.recv() => w,
                () = tokio::time::sleep(pause) => Some(()),
            },
        };
        if woken.is_none() {
            return;
        }
        while wake.try_recv().is_ok() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use infrasonic_subsonic::Auth;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn ids(store: &ScrobbleStore) -> Vec<(String, u64)> {
        store
            .first(usize::MAX)
            .unwrap()
            .into_iter()
            .map(|p| (p.id, p.time_ms))
            .collect()
    }

    #[test]
    fn keeps_plays_in_order_across_opening_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = ScrobbleStore::open(dir.path(), "server").unwrap();
        store.push("a", 1).unwrap();
        store.push("b", 2).unwrap();
        let first = store.first(1).unwrap();
        store.remove(&first[0]).unwrap();
        store.push("c", 3).unwrap();
        // The same file is the same store while it is open.
        assert!(Arc::ptr_eq(
            &store,
            &ScrobbleStore::open(dir.path(), "server").unwrap()
        ));
        drop(store);
        let store = ScrobbleStore::open(dir.path(), "server").unwrap();
        assert_eq!(ids(&store), [("b".into(), 2), ("c".into(), 3)]);
        assert!(
            ScrobbleStore::open(dir.path(), "other")
                .unwrap()
                .is_empty()
                .unwrap()
        );
    }

    #[test]
    fn drops_the_oldest_beyond_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let store = ScrobbleStore::open(dir.path(), "server").unwrap();
        let txn = store.db.begin_write().unwrap();
        {
            let mut table = txn.open_table(PENDING).unwrap();
            let value = 0u64.to_le_bytes();
            for seq in 0..MAX_PENDING {
                table.insert(seq, value.as_slice()).unwrap();
            }
        }
        txn.commit().unwrap();
        store.push("new", 7).unwrap();
        assert_eq!(store.len().unwrap(), MAX_PENDING);
        let first = store.first(1).unwrap();
        assert_eq!(first[0].seq, 1);
        store.push(&"x".repeat(MAX_ID + 1), 8).unwrap();
        assert_eq!(store.len().unwrap(), MAX_PENDING);
    }

    fn client(server: &MockServer) -> Client {
        Client::builder(
            &server.uri(),
            Auth::Token {
                username: "u".into(),
                password: "p".into(),
            },
        )
        .build()
        .unwrap()
    }

    fn ok() -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "subsonic-response": { "status": "ok", "version": "1.16.1" }
        }))
    }

    #[tokio::test]
    async fn submits_in_order_with_the_time_played_once_the_server_is_back() {
        let server = MockServer::start().await;
        let dir = tempfile::tempdir().unwrap();
        let store = ScrobbleStore::open(dir.path(), "server").unwrap();
        for (i, id) in ["a", "b", "c"].iter().enumerate() {
            store.push(id, 1000 + i as u64).unwrap();
        }
        let (tx, mut rx) = mpsc::unbounded_channel();

        let bad_gateway = Mock::given(path("/rest/scrobble"))
            .respond_with(ResponseTemplate::new(502))
            .mount_as_scoped(&server)
            .await;
        assert_eq!(
            flush(&client(&server), &store, &tx, true).await,
            Flushed::Later
        );
        // the log tells how many wait
        let Ok(SessionEvent::Error(e)) = rx.try_recv() else {
            panic!("no error");
        };
        assert!(
            e.starts_with("scrobble failed, 3 waiting to be sent later: "),
            "{e}"
        );
        assert_eq!(store.waiting(), "3 waiting");
        drop(bad_gateway);

        // The server does not know "b" any more: it is dropped, the others go through.
        Mock::given(method("GET"))
            .and(path("/rest/scrobble"))
            .and(query_param("id", "b"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "subsonic-response": { "status": "failed", "version": "1.16.1",
                    "error": { "code": 70, "message": "not found" } }
            })))
            .mount(&server)
            .await;
        Mock::given(path("/rest/scrobble"))
            .respond_with(ok())
            .mount(&server)
            .await;
        assert_eq!(
            flush(&client(&server), &store, &tx, true).await,
            Flushed::All
        );
        assert!(store.is_empty().unwrap());

        let sent: Vec<(String, String, String)> = server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.url.path() == "/rest/scrobble")
            .skip(1)
            .map(|r| {
                let q = |k: &str| {
                    r.url
                        .query_pairs()
                        .find(|(n, _)| n == k)
                        .map(|(_, v)| v.into_owned())
                        .unwrap_or_default()
                };
                (q("id"), q("time"), q("submission"))
            })
            .collect();
        let want = |id: &str, time: &str| (id.to_string(), time.to_string(), "true".to_string());
        assert_eq!(
            sent,
            [want("a", "1000"), want("b", "1001"), want("c", "1002")]
        );
        let mut scrobbled = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            scrobbled.push(ev);
        }
        assert_eq!(
            scrobbled,
            [
                SessionEvent::Scrobbled { id: "a".into() },
                SessionEvent::Scrobbled { id: "c".into() }
            ]
        );
    }

    #[tokio::test]
    async fn the_task_submits_when_woken_and_ends_with_the_session() {
        let server = MockServer::start().await;
        Mock::given(path("/rest/scrobble"))
            .respond_with(ok())
            .mount(&server)
            .await;
        let dir = tempfile::tempdir().unwrap();
        let slot = Arc::new(Mutex::new(None));
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (wake, woken) = mpsc::unbounded_channel();
        let task = tokio::spawn(run(client(&server), slot.clone(), tx, woken));

        let store = ScrobbleStore::open(dir.path(), "server").unwrap();
        store.push("a", 1).unwrap();
        *slot.lock() = Some(store.clone());
        wake.send(()).unwrap();
        assert_eq!(
            rx.recv().await,
            Some(SessionEvent::Scrobbled { id: "a".into() })
        );
        assert!(store.is_empty().unwrap());
        drop(wake);
        task.await.unwrap();
    }
}

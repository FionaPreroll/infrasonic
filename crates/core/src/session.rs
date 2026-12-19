// SPDX-License-Identifier: GPL-3.0-only
//! A connected session: Subsonic client + playback engine + scrobbling + queue sync.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use infrasonic_engine::output::OutputFactory;
use infrasonic_engine::{
    Command, Engine, EngineConfig, Event, QueueEntry, Snapshot, SnapshotReader, SourceProvider,
    Track,
};
use infrasonic_subsonic::{Child, Client, ServerInfo, StarTarget, StreamOptions};
use tokio::sync::mpsc;

use crate::cache::AudioCache;
use crate::config::Profile;
use crate::http::{Failure, HttpSourceProvider};
use crate::resume::ResumeStore;
use crate::scrobble::{ScrobbleAction, ScrobbleTracker};
use crate::scrobbles::{self, ScrobbleStore};
use crate::settings::{Offline, Playback};
use crate::{CoreError, track_from_child};

/// Events for frontends.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    /// Forwarded engine event.
    Engine(Event),
    /// A play was submitted to the server.
    Scrobbled { id: String },
    /// A song was downloaded for offline use.
    Pinned { id: String },
    /// A background operation failed.
    Error(String),
}

/// Limits for recursive directory expansion.
const MAX_DEPTH: usize = 8;
const MAX_SONGS: usize = 5000;

/// A connected server plus the engine that plays from it.
#[derive(Debug)]
pub struct Session {
    client: Client,
    info: ServerInfo,
    engine: Engine,
    provider: HttpSourceProvider,
    /// The settings the session follows (see [`Session::apply`]).
    settings: parking_lot::Mutex<Applied>,
    profile_name: String,
    events: mpsc::UnboundedSender<SessionEvent>,
    scrobbles: Arc<parking_lot::Mutex<Option<Arc<ScrobbleStore>>>>,
    /// Asks the task that submits the kept plays to try now.
    submit: mpsc::UnboundedSender<()>,
    resume: Arc<parking_lot::Mutex<Option<ResumeStore>>>,
    /// How many songs after the next one are loaded ahead into the cache.
    preload: Arc<AtomicUsize>,
    /// Whether plays go to the server.
    scrobble: Arc<AtomicBool>,
}

/// The settings a session follows, and the network it is on.
#[derive(Debug)]
struct Applied {
    playback: Playback,
    offline: Offline,
    metered: bool,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Songs at `kbps` (0: the files as they are) in `format` (empty: the server's choice).
fn stream_options(kbps: u32, format: &str) -> StreamOptions {
    if kbps > 0 {
        StreamOptions {
            max_bit_rate: Some(kbps),
            format: (!format.is_empty()).then(|| format.to_string()),
            ..StreamOptions::default()
        }
    } else {
        StreamOptions {
            format: Some("raw".into()),
            ..StreamOptions::default()
        }
    }
}

impl Session {
    /// Connect to the server of `profile` and start an engine with the given output.
    /// Must be called from within a Tokio runtime.
    pub async fn connect(
        profile_name: &str,
        profile: &Profile,
        playback: Playback,
        output: Box<dyn OutputFactory>,
    ) -> Result<(Self, mpsc::UnboundedReceiver<SessionEvent>), CoreError> {
        let client = crate::config::client(profile_name, profile)?;
        let info = client.connect().await?;
        Ok(Self::with_client(
            client,
            info,
            profile_name,
            playback,
            output,
        ))
    }

    /// A session that does not talk to the server on start, for playing pinned songs while
    /// the server is unreachable. Requests made later still go to the server.
    pub fn offline(
        profile_name: &str,
        profile: &Profile,
        playback: Playback,
        output: Box<dyn OutputFactory>,
    ) -> Result<(Self, mpsc::UnboundedReceiver<SessionEvent>), CoreError> {
        let client = crate::config::client(profile_name, profile)?;
        Ok(Self::with_client(
            client,
            ServerInfo::default(),
            profile_name,
            playback,
            output,
        ))
    }

    /// Build a session around an already connected client. It follows `playback` and the
    /// default offline settings until [`Session::apply`] says otherwise.
    pub fn with_client(
        client: Client,
        info: ServerInfo,
        profile_name: &str,
        playback: Playback,
        output: Box<dyn OutputFactory>,
    ) -> (Self, mpsc::UnboundedReceiver<SessionEvent>) {
        let handle = tokio::runtime::Handle::current();
        let provider = HttpSourceProvider::new(
            client.clone(),
            handle.clone(),
            stream_options(playback.max_bit_rate, &playback.format),
        );
        let engine = Engine::new(
            EngineConfig {
                volume: playback.volume,
                replay_gain: playback.replay_gain_config(),
                crossfade: playback.crossfade_secs,
                ..EngineConfig::default()
            },
            Arc::new(provider.clone()),
            output,
        );
        let (tx, rx) = mpsc::unbounded_channel();
        let scrobbles = Arc::default();
        let resume = Arc::default();
        let preload = Arc::new(AtomicUsize::new(playback.preload_songs as usize));
        let scrobble = Arc::new(AtomicBool::new(playback.scrobble));
        let (submit, wake) = mpsc::unbounded_channel();
        handle.spawn(scrobbles::run(
            client.clone(),
            Arc::clone(&scrobbles),
            tx.clone(),
            wake,
        ));
        spawn_event_pump(Pump {
            events: engine.events().clone(),
            tx: tx.clone(),
            client: client.clone(),
            handle,
            scrobble: Arc::clone(&scrobble),
            scrobbles: Arc::clone(&scrobbles),
            submit: submit.clone(),
            provider: provider.clone(),
            snapshot: engine.snapshot_reader(),
            preload: Arc::clone(&preload),
            resume: Arc::clone(&resume),
        });
        let session = Self {
            client,
            info,
            engine,
            provider,
            settings: parking_lot::Mutex::new(Applied {
                playback,
                offline: Offline::default(),
                metered: false,
            }),
            profile_name: profile_name.to_string(),
            events: tx,
            scrobbles,
            submit,
            resume,
            preload,
            scrobble,
        };
        session.follow_quality(&session.settings.lock());
        (session, rx)
    }

    pub fn client(&self) -> &Client {
        &self.client
    }
    pub fn server_info(&self) -> &ServerInfo {
        &self.info
    }
    pub fn profile_name(&self) -> &str {
        &self.profile_name
    }
    /// The playback settings the session follows.
    pub fn playback_config(&self) -> Playback {
        self.settings.lock().playback.clone()
    }
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Send a command to the engine.
    pub fn send(&self, cmd: Command) {
        self.engine.send(cmd);
    }

    /// Current engine state.
    pub fn snapshot(&self) -> Snapshot {
        self.engine.snapshot()
    }

    /// What opens the songs this session plays: local files, the cache, or the server.
    pub fn source_provider(&self) -> Arc<dyn SourceProvider> {
        Arc::new(self.provider.clone())
    }

    /// Use a song cache and pinned songs (see [`AudioCache`]).
    pub fn set_cache(&self, cache: Option<Arc<AudioCache>>) {
        self.provider.set_cache(cache);
    }

    pub fn cache(&self) -> Option<Arc<AudioCache>> {
        self.provider.cache()
    }

    /// Keep plays in `store` until the server took them, and submit those already kept.
    /// Without a store a play that fails is lost.
    pub fn set_scrobble_store(&self, store: Option<Arc<ScrobbleStore>>) {
        *self.scrobbles.lock() = store;
        let _ = self.submit.send(());
    }

    /// Apply settings at once, to what plays now and what comes: quality, ReplayGain,
    /// crossfade, resuming, scrobbling, the queue on the server, preloading, the quality of songs
    /// kept offline and the size of the song cache. Volume and speed are what plays now: the
    /// players set them as the user changes them (`Command::SetVolume`, `Command::SetSpeed`).
    /// The output device opens with the session.
    pub fn apply(&self, playback: &Playback, offline: &Offline) {
        let mut now = self.settings.lock();
        let old = &now.playback;
        if old.replay_gain_config() != playback.replay_gain_config() {
            self.send(Command::SetReplayGain(playback.replay_gain_config()));
        }
        if old.crossfade_secs != playback.crossfade_secs {
            self.send(Command::SetCrossfade(playback.crossfade_secs));
        }
        if old.resume_after_minutes != playback.resume_after_minutes {
            self.send_resume(playback.resume_after_minutes);
        }
        self.scrobble.store(playback.scrobble, Ordering::Relaxed);
        self.preload
            .store(playback.preload_songs as usize, Ordering::Relaxed);
        if let Some(cache) = self.cache() {
            cache.set_max_bytes(offline.cache_mb << 20);
        }
        now.playback = playback.clone();
        now.offline = offline.clone();
        self.follow_quality(&now);
    }

    /// Whether the network costs (mobile data): songs opened from now on then stream in the
    /// mobile bit rate. Songs kept offline stay in theirs.
    pub fn set_metered(&self, metered: bool) {
        let mut now = self.settings.lock();
        now.metered = metered;
        self.follow_quality(&now);
    }

    /// The quality of songs opened and kept from now on.
    fn follow_quality(&self, now: &Applied) {
        let p = &now.playback;
        self.provider
            .set_options(stream_options(p.stream_bit_rate(now.metered), &p.format));
        self.provider.set_pin_options(Some(stream_options(
            now.offline.keep_bit_rate(p),
            &p.format,
        )));
    }

    /// Keep where long tracks were left in `store`, and start them there again, as
    /// `resume_after_minutes` says.
    pub fn set_resume_store(&self, store: ResumeStore) {
        *self.resume.lock() = Some(store);
        let after_minutes = self.settings.lock().playback.resume_after_minutes;
        self.send_resume(after_minutes);
    }

    /// Which tracks start where they were left: those of at least `after_minutes` minutes.
    fn send_resume(&self, after_minutes: u32) {
        let points = self.resume.lock().as_ref().map(ResumeStore::points);
        self.send(Command::SetResume {
            min_duration: (after_minutes > 0).then(|| f64::from(after_minutes) * 60.0),
            points: points.unwrap_or_default(),
        });
    }

    /// Where the track `id` was left, in seconds.
    pub fn resume_position(&self, id: &str) -> Option<f64> {
        self.resume.lock().as_ref()?.get(id)
    }

    /// How many plays wait to be submitted, in words for the error report.
    pub fn scrobbles_waiting(&self) -> String {
        if !self.scrobble.load(Ordering::Relaxed) {
            return "off".into();
        }
        self.scrobbles
            .lock()
            .as_ref()
            .map_or_else(|| "not kept".into(), |s| s.waiting())
    }

    /// The file the song `id` plays from without the server, if there is one (see
    /// [`AudioCache::lookup`]).
    pub fn local_file(&self, id: &str) -> Option<std::path::PathBuf> {
        self.provider.local_file(id)
    }

    /// Whether the server answered on connect (false for [`Session::offline`]).
    pub fn is_online(&self) -> bool {
        !self.info.version.is_empty()
    }

    /// Download one song for offline use, reported as [`SessionEvent::Pinned`]. Dropping the
    /// future stops the download. [`crate::offline::Downloads`] queues them.
    pub async fn pin_song(&self, song: Child) -> Result<(), Failure> {
        pin_song(&self.provider, &self.events, song).await
    }

    /// Where songs of the local library come from ([`crate::is_local`]).
    pub fn set_local_files(&self, local: Option<Arc<dyn crate::http::LocalFiles>>) {
        self.provider.set_local_files(local);
    }

    /// Remove pinned songs.
    pub fn unpin(&self, ids: &[String]) {
        if let Some(c) = self.cache() {
            for id in ids {
                c.unpin(id);
            }
        }
    }

    /// Replace the queue with `songs` and start playing at `start`.
    pub fn play_songs(&self, songs: &[Child], start: usize) {
        let tracks: Vec<Track> = songs
            .iter()
            .filter(|c| !c.is_dir)
            .map(track_from_child)
            .collect();
        if tracks.is_empty() {
            return;
        }
        self.send(Command::SetQueue {
            tracks,
            start: start.min(songs.len().saturating_sub(1)),
            position: 0.0,
            play: true,
        });
    }

    /// Append songs to the queue.
    pub fn enqueue(&self, songs: &[Child]) {
        let tracks: Vec<Track> = songs
            .iter()
            .filter(|c| !c.is_dir)
            .map(track_from_child)
            .collect();
        if !tracks.is_empty() {
            self.send(Command::Append(tracks));
        }
    }

    /// Insert songs after the current one.
    pub fn enqueue_next(&self, songs: &[Child]) {
        let tracks: Vec<Track> = songs
            .iter()
            .filter(|c| !c.is_dir)
            .map(track_from_child)
            .collect();
        if !tracks.is_empty() {
            self.send(Command::InsertNext(tracks));
        }
    }

    /// All songs below a directory, depth first, in server order.
    pub async fn directory_songs(&self, id: &str) -> Result<Vec<Child>, CoreError> {
        let mut out = Vec::new();
        let mut stack = vec![(id.to_string(), 0usize)];
        let mut dirs_seen = std::collections::HashSet::new();
        while let Some((dir, depth)) = stack.pop() {
            if !dirs_seen.insert(dir.clone()) || depth > MAX_DEPTH {
                continue;
            }
            let d = self.client.get_music_directory(&dir).await?;
            let mut subdirs = Vec::new();
            for c in d.child {
                if c.is_dir {
                    subdirs.push((c.id, depth + 1));
                } else {
                    out.push(c);
                    if out.len() >= MAX_SONGS {
                        return Ok(out);
                    }
                }
            }
            // Reverse so that popping keeps the server order.
            stack.extend(subdirs.into_iter().rev());
        }
        Ok(out)
    }

    /// All songs of an artist (ID3), album by album.
    pub async fn artist_songs(&self, artist_id: &str) -> Result<Vec<Child>, CoreError> {
        let artist = self.client.get_artist(artist_id).await?;
        let mut out = Vec::new();
        for album in artist.album {
            let a = self.client.get_album(&album.id).await?;
            out.extend(a.song);
            if out.len() >= MAX_SONGS {
                break;
            }
        }
        Ok(out)
    }

    /// Star or unstar an item. Returns the new state.
    pub async fn set_starred(&self, target: &StarTarget, starred: bool) -> Result<bool, CoreError> {
        if starred {
            self.client.star(target).await?;
        } else {
            self.client.unstar(target).await?;
        }
        Ok(starred)
    }

    /// Update the starred flag of queue entries for a song.
    pub fn mark_track_starred(&self, id: &str, starred: bool) {
        let snap = self.snapshot();
        if let Some(e) = snap.queue.iter().find(|e| e.track.id == id) {
            let mut t = e.track.clone();
            t.starred = starred;
            self.send(Command::UpdateTrack(t));
        }
    }

    /// Save the queue and position to the server (`savePlayQueue`). Songs of the local
    /// library stay out: the server does not know them.
    pub async fn save_play_queue(&self) -> Result<(), CoreError> {
        let snap = self.snapshot();
        let ids = server_ids(&snap);
        let current = snap
            .current
            .as_ref()
            .map(|e| e.track.id.clone())
            .filter(|id| crate::on_server(id));
        let pos = (snap.position * 1000.0) as u64;
        self.client
            .save_play_queue(&ids, current.as_deref(), Some(pos))
            .await?;
        Ok(())
    }

    /// Restore the queue saved on the server, paused at the saved position.
    /// Returns the number of restored songs.
    pub async fn load_play_queue(&self) -> Result<usize, CoreError> {
        let Some(pq) = self.client.get_play_queue().await? else {
            return Ok(0);
        };
        let tracks: Vec<Track> = pq.entry.iter().map(track_from_child).collect();
        if tracks.is_empty() {
            return Ok(0);
        }
        let start = pq
            .current
            .as_ref()
            .and_then(|c| tracks.iter().position(|t| &t.id == c))
            .unwrap_or(0);
        let n = tracks.len();
        self.send(Command::SetQueue {
            tracks,
            start,
            position: pq.position.unwrap_or(0) as f64 / 1000.0,
            play: false,
        });
        Ok(n)
    }

    /// Save the queue to a playlist, creating it or replacing an existing one.
    pub async fn save_queue_as_playlist(
        &self,
        name: &str,
        overwrite_id: Option<&str>,
    ) -> Result<(), CoreError> {
        let ids = server_ids(&self.snapshot());
        match overwrite_id {
            Some(id) => self.client.replace_playlist(id, &ids).await?,
            None => {
                self.client.create_playlist(name, &ids).await?;
            }
        }
        Ok(())
    }

    /// Save the queue if configured and stop playback. The engine keeps running until the
    /// session is dropped.
    pub async fn finish(&self) -> Result<(), CoreError> {
        let sync = self.settings.lock().playback.sync_queue;
        let result = if sync && !self.snapshot().queue.is_empty() {
            self.save_play_queue().await
        } else {
            Ok(())
        };
        self.engine.send(Command::Stop);
        result
    }

    /// Shut down: optionally save the queue, then stop the engine.
    pub async fn shutdown(self) -> Result<(), CoreError> {
        let result = self.finish().await;
        drop(self.engine);
        result
    }
}

/// The songs of the queue the server knows: all but those of the local library and stations.
fn server_ids(snap: &Snapshot) -> Vec<String> {
    snap.queue
        .iter()
        .map(|e| e.track.id.clone())
        .filter(|id| crate::on_server(id))
        .collect()
}

/// Download a song into the pinned store unless it is there already, and report it.
async fn pin_song(
    provider: &HttpSourceProvider,
    tx: &mpsc::UnboundedSender<SessionEvent>,
    song: Child,
) -> Result<(), Failure> {
    let cache = provider
        .cache()
        .ok_or_else(|| Failure::Final("no song store configured".into()))?;
    if cache.is_pinned(&song.id) {
        return Ok(());
    }
    provider.pin(&song.id).await?;
    cache.note_pin(&song);
    let _ = tx.send(SessionEvent::Pinned { id: song.id });
    Ok(())
}

struct Pump {
    events: crossbeam_channel::Receiver<Event>,
    tx: mpsc::UnboundedSender<SessionEvent>,
    client: Client,
    handle: tokio::runtime::Handle,
    scrobble: Arc<AtomicBool>,
    scrobbles: Arc<parking_lot::Mutex<Option<Arc<ScrobbleStore>>>>,
    submit: mpsc::UnboundedSender<()>,
    provider: HttpSourceProvider,
    snapshot: SnapshotReader,
    resume: Arc<parking_lot::Mutex<Option<ResumeStore>>>,
    preload: Arc<AtomicUsize>,
}

/// Download the songs after the next one into the cache, one at a time once the playing and
/// the next song are in (the engine opens the next one itself, and that download is cached
/// too).
fn prefetch(p: &Pump, playing: &QueueEntry) {
    let preload = p.preload.load(Ordering::Relaxed);
    if preload == 0 || p.provider.cache().is_none_or(|c| !c.enabled()) {
        return;
    }
    // The queue is read when the chain starts: the snapshot may not show it yet.
    let (snapshot, uid) = (p.snapshot.clone(), playing.uid);
    p.provider.prefetch(&playing.track.id, move || {
        let snap = snapshot.get();
        let Some(i) = snap.queue.iter().position(|e| e.uid == uid) else {
            return Vec::new();
        };
        let ids = snap.queue.iter().skip(i + 2).take(preload);
        ids.map(|e| e.track.id.clone()).collect()
    });
}

/// Send "now playing" right away; keep a play in the store and have it submitted from there
/// (without a store, send it right away too).
fn submit(p: &Pump, action: ScrobbleAction) {
    if let ScrobbleAction::Submit { id, time_ms } = &action
        && let Some(store) = p.scrobbles.lock().clone()
    {
        match store.push(id, *time_ms) {
            Ok(()) => {
                let _ = p.submit.send(());
                return;
            }
            Err(e) => tracing::warn!("scrobbles: keeping {id} failed: {e}"),
        }
    }
    let (client, tx) = (p.client.clone(), p.tx.clone());
    p.handle.spawn(async move {
        let (id, res, submitted) = match action {
            ScrobbleAction::NowPlaying { id } => {
                let r = client.scrobble(&id, false, None).await;
                (id, r, false)
            }
            ScrobbleAction::Submit { id, time_ms } => {
                let r = client.scrobble(&id, true, Some(time_ms)).await;
                (id, r, true)
            }
        };
        match res {
            Ok(()) if submitted => {
                let _ = tx.send(SessionEvent::Scrobbled { id });
            }
            Ok(()) => {}
            Err(e) => {
                let _ = tx.send(SessionEvent::Error(format!("scrobble failed: {e}")));
            }
        }
    });
}

fn spawn_event_pump(p: Pump) {
    let _ = std::thread::Builder::new()
        .name("infrasonic-events".into())
        .spawn(move || {
            let (events, tx) = (p.events.clone(), p.tx.clone());
            let mut tracker = ScrobbleTracker::new();
            while let Ok(ev) = events.recv() {
                if let Event::TrackChanged(Some(e)) = &ev {
                    prefetch(&p, e);
                }
                if let Event::ResumePoint { id, position } = &ev
                    && let Some(store) = p.resume.lock().as_mut()
                {
                    store.set(id, *position);
                }
                let action = match &ev {
                    Event::TrackChanged(entry) => tracker.track_changed(
                        entry.as_ref().map(|e| e.track.id.as_str()),
                        entry.as_ref().and_then(|e| e.track.duration),
                        now_ms(),
                    ),
                    Event::Position { position, .. } => tracker.position(*position),
                    _ => None,
                };
                let known = |a: &ScrobbleAction| match a {
                    ScrobbleAction::NowPlaying { id } | ScrobbleAction::Submit { id, .. } => {
                        crate::on_server(id)
                    }
                };
                if p.scrobble.load(Ordering::Relaxed)
                    && let Some(action) = action.filter(known)
                {
                    submit(&p, action);
                }
                if tx.send(SessionEvent::Engine(ev)).is_err() {
                    break;
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use infrasonic_engine::output::{NullOutputFactory, OutputSpec};
    use infrasonic_subsonic::Auth;

    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn settings_apply_at_once() {
        let client = Client::builder("http://local.invalid", Auth::ApiKey { key: "k".into() })
            .build()
            .expect("client");
        let spec = OutputSpec {
            sample_rate: 48_000,
            channels: 2,
        };
        let (session, _events) = Session::with_client(
            client,
            ServerInfo::default(),
            "test",
            Playback::default(),
            Box::new(NullOutputFactory::new(spec, 1.0)),
        );
        let dir = tempfile::tempdir().expect("dir");
        session.set_cache(Some(Arc::new(AudioCache::new(
            dir.path(),
            dir.path(),
            "test",
            1 << 30,
        ))));
        assert_ne!(session.scrobbles_waiting(), "off");

        let playback = Playback {
            crossfade_secs: 4.0,
            replay_gain: crate::settings::ReplayGainSetting::Off,
            scrobble: false,
            sync_queue: false,
            preload_songs: 0,
            ..Playback::default()
        };
        let offline = Offline {
            cache_mb: 512,
            ..Offline::default()
        };
        session.apply(&playback, &offline);

        assert_eq!(session.scrobbles_waiting(), "off");
        assert!(!session.scrobble.load(Ordering::Relaxed));
        assert_eq!(session.preload.load(Ordering::Relaxed), 0);
        assert_eq!(session.cache().map(|c| c.max_bytes()), Some(512 << 20));
        assert_eq!(session.playback_config(), playback);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn songs_stream_and_are_kept_as_applied() {
        let client = Client::builder("http://local.invalid", Auth::ApiKey { key: "k".into() })
            .build()
            .expect("client");
        let spec = OutputSpec {
            sample_rate: 48_000,
            channels: 2,
        };
        let (session, _events) = Session::with_client(
            client,
            ServerInfo::default(),
            "test",
            Playback::default(),
            Box::new(NullOutputFactory::new(spec, 1.0)),
        );
        let at = |kbps: u32, format: &str| StreamOptions {
            max_bit_rate: Some(kbps),
            format: Some(format.into()),
            ..StreamOptions::default()
        };
        let files = stream_options(0, "opus");
        assert_eq!(files.format.as_deref(), Some("raw"));
        assert_eq!(
            session.provider.options(),
            (files.clone(), Some(files.clone()))
        );

        let mut playback = Playback {
            max_bit_rate: 320,
            mobile_bit_rate: Some(96),
            format: "opus".into(),
            ..Playback::default()
        };
        let mut offline = Offline::default();
        session.apply(&playback, &offline);
        assert_eq!(
            session.provider.options(),
            (at(320, "opus"), Some(at(320, "opus")))
        );
        // On mobile data songs stream in the mobile bit rate; kept songs stay at the Wi-Fi one.
        session.set_metered(true);
        assert_eq!(
            session.provider.options(),
            (at(96, "opus"), Some(at(320, "opus")))
        );
        offline.download_bit_rate = Some(0);
        session.apply(&playback, &offline);
        assert_eq!(
            session.provider.options(),
            (at(96, "opus"), Some(files.clone()))
        );
        session.set_metered(false);
        playback.max_bit_rate = 0;
        offline.download_bit_rate = Some(128);
        session.apply(&playback, &offline);
        assert_eq!(session.provider.options(), (files, Some(at(128, "opus"))));
    }
}

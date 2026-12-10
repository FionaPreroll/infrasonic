// SPDX-License-Identifier: GPL-3.0-only
//! The [`Infrasonic`] object: one connected server and the engine that plays from it.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use infrasonic_core::cache::AudioCache;
use infrasonic_core::http::Failure;
use infrasonic_core::scrobbles::ScrobbleStore;
use infrasonic_core::settings::{Playback, Settings};
use infrasonic_core::{Session, SessionEvent};
use infrasonic_engine::output::{CpalOutputFactory, NullOutputFactory, OutputFactory, OutputSpec};
use infrasonic_engine::scope::{Scope, ScopeReader, ScopedOutputFactory};
use infrasonic_engine::spectrum::{Ballistics, Spectrum};
use infrasonic_engine::{Command, Follower};
use infrasonic_subsonic::{self as ss, Client, SearchOptions, StarTarget};
use infrasonic_visualizer::Visualizer;
use parking_lot::{Mutex, RwLock};
use tokio::sync::mpsc;

use crate::downloads::{DownloadQueue, DownloadRun, Queue};
use crate::local::{is_local_item, own};
use crate::resume::ResumeStore;
use crate::settings::{pin_quality, stream_quality};
use crate::types::*;

/// Receives playback events. Called on a background thread; keep it short.
#[uniffi::export(with_foreign)]
pub trait PlayerListener: Send + Sync {
    fn on_event(&self, event: PlayerEvent);
}

/// Playback commands.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum PlayerCommand {
    Play,
    Pause,
    TogglePause,
    Stop,
    Next,
    /// Restart the song, or go to the previous one near its start.
    Previous,
    /// Absolute position in seconds.
    Seek {
        seconds: f64,
    },
    SeekBy {
        seconds: f64,
    },
    PlayIndex {
        index: u32,
    },
    Remove {
        index: u32,
    },
    Move {
        from: u32,
        to: u32,
    },
    Clear,
    /// Shuffle the queue; the current song moves to the front.
    Shuffle,
    SetRepeat {
        repeat: Repeat,
    },
    /// 0–100, on top of the system volume.
    SetVolume {
        volume: u8,
    },
}

impl From<PlayerCommand> for Command {
    fn from(c: PlayerCommand) -> Self {
        match c {
            PlayerCommand::Play => Command::Play,
            PlayerCommand::Pause => Command::Pause,
            PlayerCommand::TogglePause => Command::TogglePause,
            PlayerCommand::Stop => Command::Stop,
            PlayerCommand::Next => Command::Next,
            PlayerCommand::Previous => Command::Previous,
            PlayerCommand::Seek { seconds } => Command::Seek(seconds.max(0.0)),
            PlayerCommand::SeekBy { seconds } => Command::SeekBy(seconds),
            PlayerCommand::PlayIndex { index } => Command::PlayIndex(index as usize),
            PlayerCommand::Remove { index } => Command::Remove(index as usize),
            PlayerCommand::Move { from, to } => Command::Move {
                from: from as usize,
                to: to as usize,
            },
            PlayerCommand::Clear => Command::Clear,
            PlayerCommand::Shuffle => Command::Shuffle,
            PlayerCommand::SetRepeat { repeat } => Command::SetRepeat(repeat.into()),
            PlayerCommand::SetVolume { volume } => Command::SetVolume(volume.min(100)),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Output {
    Device,
    /// Discard audio, `speed` times faster than real time (tests).
    Null(f64),
}

impl Output {
    /// The output's factory; its streams also feed `scope`, which the visualizer reads.
    fn factory(self, scope: &Arc<Scope>) -> Box<dyn OutputFactory> {
        let scope = Arc::clone(scope);
        match self {
            Output::Device => Box::new(ScopedOutputFactory::new(
                CpalOutputFactory::default(),
                scope,
            )),
            Output::Null(speed) => Box::new(ScopedOutputFactory::new(
                NullOutputFactory::new(
                    OutputSpec {
                        sample_rate: 48_000,
                        channels: 2,
                    },
                    speed,
                ),
                scope,
            )),
        }
    }
}

struct Active {
    profile: ServerProfile,
    session: Arc<Session>,
    /// Where long songs of this server were left. Its own, so that a session on its way out
    /// still notes its last position for its server.
    resume: Arc<Mutex<ResumeStore>>,
}

type Listener = Arc<RwLock<Option<Arc<dyn PlayerListener>>>>;
/// The receiver for phones while the app is a TV (crates/ffi/src/tv.rs).
pub(crate) type TvReceiver = Arc<RwLock<Option<Arc<infrasonic_remote::Receiver>>>>;

/// The app's connection to infrasonic: server, library and player.
#[derive(uniffi::Object)]
pub struct Infrasonic {
    rt: tokio::runtime::Runtime,
    pub(crate) data_dir: PathBuf,
    cache_dir: PathBuf,
    output: Output,
    active: RwLock<Option<Active>>,
    listener: Listener,
    pub(crate) tv: TvReceiver,
    /// The relay for TVs while the app is a phone that passes its server on (crates/ffi/src/tv.rs).
    pub(crate) relay: RwLock<Option<Arc<infrasonic_remote::Relay>>>,
    settings: Mutex<Settings>,
    /// The network costs: streams take the mobile bit rate.
    metered: Mutex<bool>,
    /// The equalizer, if on. The app keeps presets and chooses one per output device.
    equalizer: Mutex<Option<EqualizerSettings>>,
    /// Playback speed; not saved, the app sets it.
    speed: Mutex<f32>,
    /// What every session's output plays, for the visualizer and the spectrum.
    scope: Arc<Scope>,
    pub(crate) visualizer: Arc<Visualizer>,
    /// Decodes into the scope what plays on the TV, for the visualizer here; with the session it opens songs from.
    follower: Mutex<Option<(std::sync::Weak<Session>, Follower)>>,
    /// The visualizer's favourites, skipped presets and lists (crates/ffi/src/presets.rs).
    pub(crate) presets: Mutex<infrasonic_visualizer::library::PresetLibrary>,
    /// The spectrum behind the equalizer curve, while the app shows it.
    meter: Mutex<Option<Meter>>,
    /// The download queue of each server used since the start.
    downloads: Mutex<HashMap<String, Arc<Mutex<Queue>>>>,
    /// Held by the one run of the download queue, with the task of its song at hand.
    download_task: tokio::sync::Mutex<Option<tokio::task::JoinHandle<Result<(), Failure>>>>,
    /// The music files on the device.
    pub(crate) local: Arc<infrasonic_core::local::LocalLibrary>,
    /// Where the tag editor looks albums up (others in tests).
    pub(crate) musicbrainz: RwLock<Arc<crate::local::MusicBrainz>>,
}

/// A reader of the scope and the analysis of what it read.
struct Meter {
    reader: ScopeReader,
    spec: OutputSpec,
    spectrum: Spectrum,
    ballistics: Ballistics,
    pcm: Vec<f32>,
    levels: Vec<f32>,
    last: std::time::Instant,
}

/// Audio the meter's ring holds; it is read every frame, so a quarter second is plenty.
const METER_SECONDS: f64 = 0.25;

impl Meter {
    fn new(scope: &Arc<Scope>, bands: usize) -> Self {
        let spec = scope.format().unwrap_or(OutputSpec {
            sample_rate: 48_000,
            channels: 2,
        });
        let capacity = (f64::from(spec.sample_rate) * METER_SECONDS) as usize * spec.channels;
        Self {
            reader: scope.open(capacity),
            spec,
            spectrum: Spectrum::new(spec.sample_rate, bands),
            ballistics: Ballistics::default(),
            pcm: Vec::new(),
            levels: Vec::new(),
            last: std::time::Instant::now(),
        }
    }

    fn read(&mut self, speed: SpectrumSpeed) -> SpectrumLevels {
        self.pcm.clear();
        self.reader.read(&mut self.pcm);
        if let Some(spec) = self.reader.format()
            && spec != self.spec
        {
            // A new output format: what was read so far belongs to the old one.
            self.spec = spec;
            self.spectrum = Spectrum::new(spec.sample_rate, self.spectrum.bands());
            self.pcm.clear();
        }
        self.spectrum.push(&self.pcm, self.spec.channels);
        self.spectrum.analyze(&mut self.levels);
        let now = std::time::Instant::now();
        let seconds = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        self.ballistics
            .update(&self.levels, seconds, speed.seconds());
        SpectrumLevels {
            levels: self.ballistics.levels().to_vec(),
            peaks: self.ballistics.peaks().to_vec(),
        }
    }
}

impl std::fmt::Debug for Infrasonic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Infrasonic")
            .field("data_dir", &self.data_dir)
            .field("cache_dir", &self.cache_dir)
            .field("output", &self.output)
            .finish_non_exhaustive()
    }
}

/// Marks the song downloading now in its queue, until dropped.
struct Current<'a> {
    app: &'a Infrasonic,
    queue: Arc<Mutex<Queue>>,
}

impl<'a> Current<'a> {
    fn new(app: &'a Infrasonic, queue: Arc<Mutex<Queue>>, id: &str) -> Self {
        queue.lock().current = Some(id.to_string());
        app.downloads_changed();
        Self { app, queue }
    }
}

impl Drop for Current<'_> {
    fn drop(&mut self) {
        self.queue.lock().current = None;
        self.app.downloads_changed();
    }
}

/// Waits for a runtime task and stops it when dropped (a cancelled coroutine), unlike a bare
/// [`tokio::task::JoinHandle`].
struct AbortOnDrop<'a, T>(&'a mut tokio::task::JoinHandle<T>);

impl<T> Future for AbortOnDrop<'_, T> {
    type Output = Result<T, tokio::task::JoinError>;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        std::pin::Pin::new(&mut *self.0).poll(cx)
    }
}

impl<T> Drop for AbortOnDrop<'_, T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn join_error(e: tokio::task::JoinError) -> FfiError {
    FfiError::Other {
        reason: format!("task failed: {e}"),
    }
}

const MIB: u64 = 1024 * 1024;
const SETTINGS_FILE: &str = "settings.json";
/// What the visualizer's Auto found on this device.
const AUTO_FILE: &str = "visualizer-auto.json";
const PROFILES_FILE: &str = "profiles.json";
/// The profile id of a session without server ([`Infrasonic::connect_local`]).
pub(crate) const LOCAL_ONLY: &str = "local";

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(v) => Some(v),
        Err(e) => {
            tracing::warn!("ignoring {}: {e}", path.display());
            None
        }
    }
}

/// Write a file atomically (temporary file + rename), creating its directory.
pub(crate) fn write_json<T: serde::Serialize>(path: &std::path::Path, value: &T) -> Result<()> {
    let io = |e: std::io::Error| FfiError::Other {
        reason: format!("cannot write {}: {e}", path.display()),
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let tmp = path.with_extension("json.part");
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| FfiError::Other {
        reason: e.to_string(),
    })?;
    std::fs::write(&tmp, bytes).map_err(io)?;
    std::fs::rename(&tmp, path).map_err(io)
}

/// The engine's resume setting.
fn resume_min_duration(p: &Playback) -> Option<f64> {
    (p.resume_after_minutes > 0).then(|| f64::from(p.resume_after_minutes) * 60.0)
}

impl Infrasonic {
    /// A session's playback settings: the bit rate for the network, the system's volume (the app
    /// has none of its own), and no queue on the server (the app saves it when it goes to the
    /// background).
    fn session_config(&self, settings: &Settings) -> Playback {
        let (max_bit_rate, format) = stream_quality(&settings.playback, *self.metered.lock());
        Playback {
            max_bit_rate,
            format: format.unwrap_or_default(),
            volume: 100,
            sync_queue: false,
            ..settings.playback.clone()
        }
    }

    /// Hands what changed from `old` to the session.
    fn apply(&self, old: &Settings, new: &Settings) {
        let Ok(session) = self.session() else {
            return;
        };
        let (o, n) = (&old.playback, &new.playback);
        if (o.max_bit_rate, o.mobile_bit_rate, &o.format)
            != (n.max_bit_rate, n.mobile_bit_rate, &n.format)
        {
            let (kbps, format) = stream_quality(n, *self.metered.lock());
            session.set_max_bit_rate(kbps, format);
        }
        if pin_quality(old) != pin_quality(new) {
            session.set_pin_bit_rate(Some(pin_quality(new)));
        }
        if o.replay_gain_config() != n.replay_gain_config() {
            session.send(Command::SetReplayGain(n.replay_gain_config()));
        }
        if o.crossfade_secs != n.crossfade_secs {
            session.send(Command::SetCrossfade(n.crossfade_secs));
        }
        if o.resume_after_minutes != n.resume_after_minutes {
            let points = self
                .active
                .read()
                .as_ref()
                .map(|a| a.resume.lock().points())
                .unwrap_or_default();
            session.send(Command::SetResume {
                min_duration: resume_min_duration(n),
                points,
            });
        }
        if old.offline.cache_mb != new.offline.cache_mb
            && let Some(active) = self.active.read().as_ref()
        {
            let cache = AudioCache::new(
                &self.cache_dir,
                &self.data_dir,
                &active.profile.key(),
                new.offline.cache_mb * MIB,
            );
            cache.evict();
            active.session.set_cache(Some(Arc::new(cache)));
        }
    }

    fn build(data_dir: String, cache_dir: String, output: Output) -> Result<Arc<Self>> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("infrasonic-rt")
            .enable_all()
            .build()
            .map_err(|e| FfiError::Other {
                reason: format!("cannot start runtime: {e}"),
            })?;
        let data_dir: PathBuf = data_dir.into();
        let settings = crate::settings::load(&data_dir.join(SETTINGS_FILE));
        let presets = Mutex::new(crate::presets::load(&data_dir));
        let scope = Scope::new();
        let visualizer = Arc::new(Visualizer::new(Arc::clone(&scope)));
        visualizer.keep_auto_memory(data_dir.join(AUTO_FILE));
        crate::android::set_visualizer(&visualizer);
        let local = Arc::new(infrasonic_core::local::LocalLibrary::new(
            data_dir.join("library"),
        ));
        Ok(Arc::new(Self {
            rt,
            data_dir,
            cache_dir: cache_dir.into(),
            output,
            active: RwLock::new(None),
            listener: Arc::new(RwLock::new(None)),
            tv: Arc::new(RwLock::new(None)),
            relay: RwLock::new(None),
            settings: Mutex::new(settings),
            metered: Mutex::new(false),
            equalizer: Mutex::new(None),
            speed: Mutex::new(1.0),
            visualizer,
            scope,
            follower: Mutex::new(None),
            meter: Mutex::new(None),
            downloads: Mutex::new(HashMap::new()),
            download_task: tokio::sync::Mutex::new(None),
            local,
            musicbrainz: RwLock::default(),
            presets,
        }))
    }

    /// Phones get the whole state again: the session began or ended.
    fn tv_resync(&self) {
        if let Some(tv) = self.tv.read().clone() {
            tv.resync();
        }
    }

    fn queue_file(&self) -> Option<PathBuf> {
        let key = self.active.read().as_ref()?.profile.key();
        Some(self.data_dir.join("queue").join(format!("{key}.json")))
    }

    /// Run a future on the runtime (reqwest needs Tokio; Kotlin polls the result).
    pub(crate) async fn run<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: Future<Output = Result<T>> + Send + 'static,
    {
        self.run_with(f).await
    }

    /// [`Self::run`] for calls with errors of their own.
    pub(crate) async fn run_with<T, E, F>(&self, f: F) -> Result<T, E>
    where
        T: Send + 'static,
        E: From<FfiError> + Send + 'static,
        F: Future<Output = Result<T, E>> + Send + 'static,
    {
        self.rt.spawn(f).await.map_err(|e| E::from(join_error(e)))?
    }

    pub(crate) fn session(&self) -> Result<Arc<Session>> {
        self.active
            .read()
            .as_ref()
            .map(|a| a.session.clone())
            .ok_or(FfiError::NotConnected)
    }

    /// The server's client; none in a session for the local library only.
    fn client(&self) -> Result<Client> {
        if self.is_local_only() {
            return Err(FfiError::NotConnected);
        }
        Ok(self.session()?.client().clone())
    }

    /// Run `f` with a client on the runtime.
    async fn with_client<T, F, Fut>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(Client) -> Fut,
        Fut: Future<Output = Result<T>> + Send + 'static,
    {
        let c = self.client()?;
        self.run(f(c)).await
    }

    fn cache(&self) -> Option<Arc<AudioCache>> {
        self.active.read().as_ref().and_then(|a| a.session.cache())
    }

    /// The download queue of the connected server, loaded once per server.
    fn download_queue_of_server(&self) -> Result<Arc<Mutex<Queue>>> {
        let key = self
            .active
            .read()
            .as_ref()
            .map(|a| a.profile.key())
            .ok_or(FfiError::NotConnected)?;
        let path = self.data_dir.join("downloads").join(format!("{key}.json"));
        let mut queues = self.downloads.lock();
        let queue = queues
            .entry(key)
            .or_insert_with(|| Arc::new(Mutex::new(Queue::load(path))));
        Ok(queue.clone())
    }

    fn pinned_ids(&self) -> HashSet<String> {
        self.cache()
            .map(|c| c.pinned().into_iter().map(|s| s.id).collect())
            .unwrap_or_default()
    }

    fn downloads_changed(&self) {
        let listener = self.listener.read().clone();
        if let Some(l) = listener {
            l.on_event(PlayerEvent::DownloadsChanged);
        }
    }

    /// Start a session for `profile` with an already connected (or offline) client.
    fn start(&self, profile: ServerProfile, client: Client, info: ss::ServerInfo) -> ServerStatus {
        let _guard = self.rt.enter();
        let settings = self.settings.lock().clone();
        let status = ServerStatus::from_info(&info, &client);
        let (session, events) = Session::with_client(
            client,
            info,
            &profile.name,
            self.session_config(&settings),
            self.output.factory(&self.scope),
        );
        session.set_local_files(Some(self.local.clone()));
        session.set_cache(Some(Arc::new(AudioCache::new(
            &self.cache_dir,
            &self.data_dir,
            &profile.key(),
            settings.offline.cache_mb * MIB,
        ))));
        match ScrobbleStore::open(&self.data_dir, &profile.key()) {
            Ok(store) => session.set_scrobble_store(Some(store)),
            Err(e) => tracing::warn!("scrobbles are not kept while the server is away: {e}"),
        }
        session.set_pin_bit_rate(Some(pin_quality(&settings)));
        let eq = self
            .equalizer
            .lock()
            .as_ref()
            .map(EqualizerSettings::to_engine);
        if eq.is_some() {
            session.send(Command::SetEqualizer(eq));
        }
        let speed = *self.speed.lock();
        if speed != 1.0 {
            session.send(Command::SetSpeed(speed));
        }
        if settings.playback.crossfade_secs > 0.0 {
            session.send(Command::SetCrossfade(settings.playback.crossfade_secs));
        }
        let resume = ResumeStore::load(
            self.data_dir
                .join("resume")
                .join(format!("{}.json", profile.key())),
        );
        session.send(Command::SetResume {
            min_duration: resume_min_duration(&settings.playback),
            points: resume.points(),
        });
        let resume = Arc::new(Mutex::new(resume));
        forward_events(
            events,
            self.listener.clone(),
            self.tv.clone(),
            resume.clone(),
        );
        let old = self.active.write().replace(Active {
            profile,
            session: Arc::new(session),
            resume,
        });
        drop(old);
        self.tv_resync();
        status
    }
}

/// Deliver session events to the listener and to the phones from a thread of their own, so
/// that a slow listener never holds up the runtime. Ends when the session is gone.
fn forward_events(
    mut events: mpsc::UnboundedReceiver<SessionEvent>,
    listener: Listener,
    tv: TvReceiver,
    resume: Arc<Mutex<ResumeStore>>,
) {
    let _ = std::thread::Builder::new()
        .name("infrasonic-listener".into())
        .spawn(move || {
            while let Some(ev) = events.blocking_recv() {
                if let SessionEvent::Engine(infrasonic_engine::Event::ResumePoint {
                    id,
                    position,
                }) = &ev
                {
                    resume.lock().set(id, *position);
                }
                let receiver = tv.read().clone();
                if let (SessionEvent::Engine(e), Some(tv)) = (&ev, receiver) {
                    tv.engine_event(e);
                }
                let Some(ev) = PlayerEvent::from_session(ev) else {
                    continue;
                };
                // What the app shows as a problem goes into the error report too.
                if let PlayerEvent::Error { message } = &ev {
                    tracing::warn!("{message}");
                }
                let l = listener.read().clone();
                if let Some(l) = l {
                    l.on_event(ev);
                }
            }
        });
}

#[uniffi::export]
impl Infrasonic {
    /// Play through the device's audio output. `data_dir` keeps pinned songs, `cache_dir`
    /// the song cache.
    #[uniffi::constructor]
    pub fn new(data_dir: String, cache_dir: String) -> Result<Arc<Self>> {
        Self::build(data_dir, cache_dir, Output::Device)
    }

    /// Discard the audio, `speed` times faster than real time (for tests).
    #[uniffi::constructor]
    pub fn with_null_output(data_dir: String, cache_dir: String, speed: f64) -> Result<Arc<Self>> {
        Self::build(data_dir, cache_dir, Output::Null(speed.max(0.01)))
    }

    pub fn set_listener(&self, listener: Option<Arc<dyn PlayerListener>>) {
        *self.listener.write() = listener;
    }

    /// The settings every player shares (`core::settings`).
    pub fn settings(&self) -> Settings {
        self.settings.lock().clone()
    }

    /// Change and save the settings, each value brought into its range. Quality, ReplayGain,
    /// crossfade, resuming and the cache size apply right away; scrobbling and preloading from
    /// the next connection on.
    pub fn set_settings(&self, settings: Settings) {
        let settings = settings.fixed();
        let old = std::mem::replace(&mut *self.settings.lock(), settings.clone());
        if let Err(e) = write_json(&self.data_dir.join(SETTINGS_FILE), &settings) {
            tracing::warn!("{e}");
        }
        self.apply(&old, &settings);
    }

    /// Whether the network costs (mobile data): streams then take the mobile bit rate.
    pub fn set_metered(&self, metered: bool) {
        let old = std::mem::replace(&mut *self.metered.lock(), metered);
        if old != metered
            && let Ok(session) = self.session()
        {
            let (kbps, format) = stream_quality(&self.settings.lock().playback, metered);
            session.set_max_bit_rate(kbps, format);
        }
    }

    /// Turn the equalizer on with `settings`, or off with `None`. Changes fade over a few
    /// milliseconds, so they can be made while playing. Not saved: the app sets it again
    /// after a restart.
    pub fn set_equalizer(&self, settings: Option<EqualizerSettings>) {
        let eq = settings.as_ref().map(EqualizerSettings::to_engine);
        *self.equalizer.lock() = settings;
        if let Ok(session) = self.session() {
            session.send(Command::SetEqualizer(eq));
        }
    }

    pub fn equalizer(&self) -> Option<EqualizerSettings> {
        self.equalizer.lock().clone()
    }

    /// Play `speed` times as fast (0.5–3) at the same pitch; heard at once. Not saved.
    pub fn set_speed(&self, speed: f32) {
        let speed = infrasonic_engine::tempo::clamp_speed(speed);
        *self.speed.lock() = speed;
        if let Ok(session) = self.session() {
            session.send(Command::SetSpeed(speed));
        }
    }

    pub fn speed(&self) -> f32 {
        *self.speed.lock()
    }

    /// Pause when the current song ends, at the start of the next one (sleep timer).
    pub fn pause_after_current(&self, on: bool) -> Result<()> {
        self.session()?.send(Command::PauseAfterCurrent(on));
        Ok(())
    }

    /// Where a long song was left, if it starts there again (seconds).
    pub fn resume_position(&self, id: String) -> Option<f64> {
        self.active.read().as_ref()?.resume.lock().get(&id)
    }

    /// The saved servers.
    pub fn profiles(&self) -> Vec<ServerProfile> {
        read_json::<StoredProfiles>(&self.data_dir.join(PROFILES_FILE))
            .unwrap_or_default()
            .list
    }

    /// Id of the server to connect to on start.
    pub fn active_profile_id(&self) -> Option<String> {
        read_json::<StoredProfiles>(&self.data_dir.join(PROFILES_FILE))
            .unwrap_or_default()
            .active
    }

    /// Save the servers and the one in use.
    pub fn save_profiles(&self, list: Vec<ServerProfile>, active: Option<String>) -> Result<()> {
        write_json(
            &self.data_dir.join(PROFILES_FILE),
            &StoredProfiles { active, list },
        )
    }

    /// Check a server without connecting the player.
    pub async fn test_connection(&self, profile: ServerProfile) -> Result<ServerStatus> {
        let client = profile.client()?;
        self.run(async move { Ok(ServerStatus::from_info(&client.connect().await?, &client)) })
            .await
    }

    /// Connect to a server; replaces the current session (the queue starts empty).
    pub async fn connect(&self, profile: ServerProfile) -> Result<ServerStatus> {
        let client = profile.client()?;
        let c = client.clone();
        let info = self
            .run(async move { Ok(c.connect().await?) })
            .await
            .inspect_err(|e| tracing::warn!("cannot connect to the server: {e}"))?;
        Ok(self.start(profile, client, info))
    }

    /// Use a server without reaching it, for pinned songs. Library calls still try the server.
    pub fn connect_offline(&self, profile: ServerProfile) -> Result<ServerStatus> {
        let client = profile.client()?;
        Ok(self.start(profile, client, ss::ServerInfo::default()))
    }

    /// Play the local library without a server: a session whose server calls fail with
    /// [`FfiError::NotConnected`]. [`Infrasonic::connected_profile`] says [`LOCAL_ONLY`].
    pub fn connect_local(&self) -> Result<ServerStatus> {
        let profile = ServerProfile {
            id: LOCAL_ONLY.into(),
            name: String::new(),
            // Never asked: Self::client refuses this session.
            url: "http://local.invalid".into(),
            auth: ServerAuth::ApiKey { key: String::new() },
            allow_self_signed: false,
            pinned_certificate: None,
        };
        let client = profile.client()?;
        Ok(self.start(profile, client, ss::ServerInfo::default()))
    }

    /// Whether the session plays the local library only ([`Infrasonic::connect_local`]).
    pub fn is_local_only(&self) -> bool {
        self.connected_profile().as_deref() == Some(LOCAL_ONLY)
    }

    /// Stop playback and close the session.
    pub fn disconnect(&self) {
        let old = self.active.write().take();
        if let Some(a) = old {
            a.session.send(Command::Stop);
        }
        self.tv_resync();
    }

    /// Id of the connected server profile.
    pub fn connected_profile(&self) -> Option<String> {
        self.active.read().as_ref().map(|a| a.profile.id.clone())
    }

    /// Whether the session reached the server when it started.
    pub fn is_online(&self) -> bool {
        self.session().map(|s| s.is_online()).unwrap_or(false)
    }

    // --- Playback ---

    /// Replace the queue and start playing at `start`.
    pub fn play(&self, songs: Vec<Song>, start: u32) -> Result<()> {
        self.session()?
            .play_songs(&children(&songs), start as usize);
        Ok(())
    }

    /// Replace the queue without starting playback (e.g. to restore it).
    pub fn set_queue(&self, songs: Vec<Song>, start: u32, position: f64) -> Result<()> {
        let tracks: Vec<_> = children(&songs)
            .iter()
            .map(infrasonic_core::track_from_child)
            .collect();
        self.session()?.send(Command::SetQueue {
            start: (start as usize).min(tracks.len().saturating_sub(1)),
            tracks,
            position,
            play: false,
        });
        Ok(())
    }

    pub fn enqueue(&self, songs: Vec<Song>) -> Result<()> {
        self.session()?.enqueue(&children(&songs));
        Ok(())
    }

    /// Insert after the current song.
    pub fn enqueue_next(&self, songs: Vec<Song>) -> Result<()> {
        self.session()?.enqueue_next(&children(&songs));
        Ok(())
    }

    pub fn command(&self, command: PlayerCommand) -> Result<()> {
        self.session()?.send(command.into());
        Ok(())
    }

    pub fn state(&self) -> Option<PlayerState> {
        self.session()
            .ok()
            .map(|s| PlayerState::from(&s.snapshot()))
    }

    pub fn queue(&self) -> Vec<QueueItem> {
        self.session()
            .map(|s| s.snapshot().queue.iter().map(QueueItem::from).collect())
            .unwrap_or_default()
    }

    /// Save the queue and position on the device (for resuming playback later).
    pub fn save_local_queue(&self) -> Result<()> {
        let s = self.session()?;
        let Some(path) = self.queue_file() else {
            return Err(FfiError::NotConnected);
        };
        let snap = s.snapshot();
        let stored = StoredQueue {
            songs: snap
                .queue
                .iter()
                .map(|e| ss::Child::from(&Song::from(&e.track)))
                .collect(),
            index: snap.current_index.unwrap_or(0) as u32,
            position: snap.position,
        };
        write_json(&path, &stored)
    }

    /// The queue last saved on the device for the connected server.
    pub fn local_queue(&self) -> Option<SavedQueue> {
        let q: StoredQueue = read_json(&self.queue_file()?)?;
        (!q.songs.is_empty()).then(|| SavedQueue {
            songs: songs(&q.songs),
            index: q.index,
            position: q.position,
        })
    }

    /// Save the queue and position on the server.
    pub async fn save_server_queue(&self) -> Result<()> {
        let s = self.session()?;
        self.run(async move { Ok(s.save_play_queue().await?) })
            .await
    }

    /// Restore the queue saved on the server (paused). Returns the number of songs.
    pub async fn load_server_queue(&self) -> Result<u32> {
        let s = self.session()?;
        self.run(async move { Ok(s.load_play_queue().await? as u32) })
            .await
    }

    /// Save the queue as a new playlist, or replace the songs of `overwrite_id`.
    pub async fn save_queue_as_playlist(
        &self,
        name: String,
        overwrite_id: Option<String>,
    ) -> Result<()> {
        let s = self.session()?;
        self.run(async move {
            Ok(s.save_queue_as_playlist(&name, overwrite_id.as_deref())
                .await?)
        })
        .await
    }

    // --- Library ---

    pub async fn artists(&self) -> Result<Vec<ArtistGroup>> {
        self.with_client(|c| async move {
            Ok(c.get_artists()
                .await?
                .index
                .iter()
                .map(ArtistGroup::from)
                .collect())
        })
        .await
    }

    /// An artist with its albums.
    pub async fn artist(&self, id: String) -> Result<Artist> {
        if is_local_item(&id) {
            return self.local_artist(own(&id));
        }
        self.with_client(|c| async move { Ok(Artist::from(&c.get_artist(&id).await?)) })
            .await
    }

    pub async fn artist_info(&self, id: String) -> Result<ArtistInfo> {
        if is_local_item(&id) {
            return Ok(ArtistInfo {
                biography: None,
                image_url: None,
                last_fm_url: None,
                similar: Vec::new(),
            });
        }
        self.with_client(|c| async move {
            let i = c.get_artist_info2(&id, 10).await?;
            Ok(ArtistInfo {
                biography: i.biography.filter(|b| !b.trim().is_empty()),
                image_url: i
                    .large_image_url
                    .or(i.medium_image_url)
                    .filter(|u| !u.is_empty()),
                last_fm_url: i.last_fm_url,
                similar: i.similar_artist.iter().map(Artist::from).collect(),
            })
        })
        .await
    }

    /// All songs of an artist, album by album.
    pub async fn artist_songs(&self, id: String) -> Result<Vec<Song>> {
        if is_local_item(&id) {
            return self.local_artist_songs(own(&id));
        }
        let s = self.session()?;
        self.run(async move { Ok(songs(&s.artist_songs(&id).await?)) })
            .await
    }

    /// Most played songs of an artist (by name, from last.fm via the server).
    pub async fn top_songs(&self, artist: String, count: u32) -> Result<Vec<Song>> {
        self.with_client(|c| async move { Ok(songs(&c.get_top_songs(&artist, count).await?)) })
            .await
    }

    /// Songs similar to an artist ("artist radio").
    pub async fn artist_radio(&self, artist_id: String, count: u32) -> Result<Vec<Song>> {
        self.with_client(
            |c| async move { Ok(songs(&c.get_similar_songs2(&artist_id, count).await?)) },
        )
        .await
    }

    /// Songs similar to a song ("song radio").
    pub async fn song_radio(&self, song_id: String, count: u32) -> Result<Vec<Song>> {
        self.with_client(|c| async move { Ok(songs(&c.get_similar_songs(&song_id, count).await?)) })
            .await
    }

    /// An album with its songs.
    pub async fn album(&self, id: String) -> Result<Album> {
        if is_local_item(&id) {
            return self.local_album(own(&id));
        }
        self.with_client(|c| async move { Ok(Album::from(&c.get_album(&id).await?)) })
            .await
    }

    pub async fn album_list(
        &self,
        kind: AlbumListKind,
        size: u32,
        offset: u32,
    ) -> Result<Vec<Album>> {
        use ss::AlbumListType as T;
        self.with_client(|c| async move {
            let list = match kind {
                AlbumListKind::ByGenre { genre } => {
                    c.get_albums_by_genre(&genre, size, offset).await?
                }
                k => {
                    let t = match k {
                        AlbumListKind::Random => T::Random,
                        AlbumListKind::Newest => T::Newest,
                        AlbumListKind::Highest => T::Highest,
                        AlbumListKind::Frequent => T::Frequent,
                        AlbumListKind::Recent => T::Recent,
                        AlbumListKind::ByName => T::AlphabeticalByName,
                        AlbumListKind::ByArtist => T::AlphabeticalByArtist,
                        AlbumListKind::Starred => T::Starred,
                        AlbumListKind::ByYear { from, to } => T::ByYear { from, to },
                        AlbumListKind::ByGenre { .. } => unreachable!("handled above"),
                    };
                    c.get_album_list2(t, size, offset).await?
                }
            };
            Ok(list.iter().map(Album::from).collect())
        })
        .await
    }

    pub async fn song(&self, id: String) -> Result<Song> {
        if is_local_item(&id) {
            return self.local_song(own(&id));
        }
        self.with_client(|c| async move { Ok(Song::from(&c.get_song(&id).await?)) })
            .await
    }

    pub async fn random_songs(&self, size: u32, genre: Option<String>) -> Result<Vec<Song>> {
        self.with_client(|c| async move {
            Ok(songs(&c.get_random_songs(size, genre.as_deref()).await?))
        })
        .await
    }

    pub async fn search(&self, query: String, count: u32, offset: u32) -> Result<SearchResult> {
        self.with_client(|c| async move {
            let r = c
                .search3(
                    &query,
                    SearchOptions {
                        artist_count: count,
                        artist_offset: offset,
                        album_count: count,
                        album_offset: offset,
                        song_count: count,
                        song_offset: offset,
                    },
                )
                .await?;
            Ok(SearchResult::from(&r))
        })
        .await
    }

    /// Every song of the library, a page at a time (`search3` with an empty query; LIB-songs). The server decides
    /// the order.
    pub async fn all_songs(&self, count: u32, offset: u32) -> Result<Vec<Song>> {
        self.with_client(|c| async move {
            let r = c
                .search3(
                    "",
                    SearchOptions {
                        artist_count: 0,
                        artist_offset: 0,
                        album_count: 0,
                        album_offset: 0,
                        song_count: count,
                        song_offset: offset,
                    },
                )
                .await?;
            Ok(songs(&r.song))
        })
        .await
    }

    pub async fn starred(&self) -> Result<SearchResult> {
        self.with_client(|c| async move {
            let r = c.get_starred2().await?;
            Ok(SearchResult {
                artists: r.artist.iter().map(Artist::from).collect(),
                albums: r.album.iter().map(Album::from).collect(),
                songs: songs(&r.song),
            })
        })
        .await
    }

    pub async fn genres(&self) -> Result<Vec<Genre>> {
        self.with_client(|c| async move {
            let mut g: Vec<Genre> = c
                .get_genres()
                .await?
                .into_iter()
                .map(|g| Genre {
                    name: g.value,
                    song_count: g.song_count,
                    album_count: g.album_count,
                })
                .collect();
            g.sort_by_key(|g| g.name.to_lowercase());
            Ok(g)
        })
        .await
    }

    pub async fn songs_by_genre(
        &self,
        genre: String,
        count: u32,
        offset: u32,
    ) -> Result<Vec<Song>> {
        self.with_client(|c| async move {
            Ok(songs(&c.get_songs_by_genre(&genre, count, offset).await?))
        })
        .await
    }

    /// A folder of the file view; `None` lists the top level.
    pub async fn folder(&self, id: Option<String>) -> Result<Folder> {
        if let Some(id) = id.as_deref().filter(|id| is_local_item(id)) {
            return self.local_folder(own(id));
        }
        self.with_client(|c| async move {
            Ok(match id {
                None => {
                    let i = c.get_indexes(None).await?;
                    Folder {
                        id: String::new(),
                        name: String::new(),
                        parent: None,
                        folders: i
                            .index
                            .iter()
                            .flat_map(|x| &x.artist)
                            .map(|a| FolderEntry {
                                id: a.id.clone(),
                                name: a.name.clone(),
                                cover_art: a.cover_art.clone(),
                            })
                            .collect(),
                        songs: songs(&i.child),
                    }
                }
                Some(id) => Folder::from(&c.get_music_directory(&id).await?),
            })
        })
        .await
    }

    /// All songs below a folder.
    pub async fn folder_songs(&self, id: String) -> Result<Vec<Song>> {
        if is_local_item(&id) {
            return self.local_folder_songs(own(&id));
        }
        let s = self.session()?;
        self.run(async move { Ok(songs(&s.directory_songs(&id).await?)) })
            .await
    }

    pub async fn set_starred(&self, kind: ItemKind, id: String, starred: bool) -> Result<()> {
        if is_local_item(&id) {
            return self.local_set_starred(own(&id), starred);
        }
        let s = self.session()?;
        let target = match kind {
            ItemKind::Song => StarTarget::id(id.clone()),
            ItemKind::Album => StarTarget::album(id.clone()),
            ItemKind::Artist => StarTarget::artist(id.clone()),
        };
        let s2 = s.clone();
        self.run(async move { Ok(s2.set_starred(&target, starred).await?) })
            .await?;
        if kind == ItemKind::Song {
            s.mark_track_starred(&id, starred);
        }
        Ok(())
    }

    /// Rate 1–5, or 0 to remove the rating.
    pub async fn set_rating(&self, id: String, rating: u8) -> Result<()> {
        self.with_client(|c| async move { Ok(c.set_rating(&id, rating.min(5)).await?) })
            .await
    }

    /// Lyrics of a song: synchronised from OpenSubsonic servers where available, otherwise
    /// plain text looked up by artist and title (`infrasonic_core::lyrics`).
    pub async fn lyrics(&self, song: Song) -> Result<Option<Lyrics>> {
        if is_local_item(&song.id) {
            return self.local_lyrics(song.id).await;
        }
        self.with_client(|c| async move {
            let l = infrasonic_core::lyrics::fetch(&c, &song.id, &song.artist, &song.title).await?;
            Ok(l.map(Lyrics::from))
        })
        .await
    }

    // --- Playlists ---

    pub async fn playlists(&self) -> Result<Vec<Playlist>> {
        self.with_client(|c| async move {
            Ok(c.get_playlists()
                .await?
                .iter()
                .map(Playlist::from)
                .collect())
        })
        .await
    }

    /// A playlist with its songs.
    pub async fn playlist(&self, id: String) -> Result<Playlist> {
        self.with_client(|c| async move { Ok(Playlist::from(&c.get_playlist(&id).await?)) })
            .await
    }

    pub async fn create_playlist(&self, name: String, song_ids: Vec<String>) -> Result<()> {
        self.with_client(|c| async move {
            c.create_playlist(&name, &song_ids).await?;
            Ok(())
        })
        .await
    }

    pub async fn add_to_playlist(&self, id: String, song_ids: Vec<String>) -> Result<()> {
        self.with_client(|c| async move {
            Ok(c.update_playlist(
                &id,
                &ss::PlaylistUpdate {
                    add_song_ids: song_ids,
                    ..ss::PlaylistUpdate::default()
                },
            )
            .await?)
        })
        .await
    }

    /// Remove the songs at these positions.
    pub async fn remove_from_playlist(&self, id: String, indexes: Vec<u32>) -> Result<()> {
        self.with_client(|c| async move {
            Ok(c.update_playlist(
                &id,
                &ss::PlaylistUpdate {
                    remove_indexes: indexes.into_iter().map(|i| i as usize).collect(),
                    ..ss::PlaylistUpdate::default()
                },
            )
            .await?)
        })
        .await
    }

    pub async fn rename_playlist(
        &self,
        id: String,
        name: String,
        comment: Option<String>,
    ) -> Result<()> {
        self.with_client(|c| async move {
            Ok(c.update_playlist(
                &id,
                &ss::PlaylistUpdate {
                    name: Some(name),
                    comment,
                    ..ss::PlaylistUpdate::default()
                },
            )
            .await?)
        })
        .await
    }

    pub async fn delete_playlist(&self, id: String) -> Result<()> {
        self.with_client(|c| async move { Ok(c.delete_playlist(&id).await?) })
            .await
    }

    // --- Bookmarks, shares, radio ---

    pub async fn bookmarks(&self) -> Result<Vec<Bookmark>> {
        self.with_client(|c| async move {
            Ok(c.get_bookmarks()
                .await?
                .iter()
                .map(|b| Bookmark {
                    song: Song::from(&b.entry),
                    position_ms: b.position,
                    comment: b.comment.clone(),
                    changed: b.changed.clone(),
                })
                .collect())
        })
        .await
    }

    pub async fn create_bookmark(
        &self,
        song_id: String,
        position_ms: u64,
        comment: Option<String>,
    ) -> Result<()> {
        self.with_client(|c| async move {
            Ok(c.create_bookmark(&song_id, position_ms, comment.as_deref())
                .await?)
        })
        .await
    }

    pub async fn delete_bookmark(&self, song_id: String) -> Result<()> {
        self.with_client(|c| async move { Ok(c.delete_bookmark(&song_id).await?) })
            .await
    }

    pub async fn shares(&self) -> Result<Vec<Share>> {
        self.with_client(
            |c| async move { Ok(c.get_shares().await?.iter().map(Share::from).collect()) },
        )
        .await
    }

    /// Share songs, an album or a playlist. `expires_ms` is a Unix time in milliseconds.
    pub async fn create_share(
        &self,
        ids: Vec<String>,
        description: Option<String>,
        expires_ms: Option<u64>,
    ) -> Result<Share> {
        self.with_client(|c| async move {
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            Ok(Share::from(
                &c.create_share(&ids, description.as_deref(), expires_ms)
                    .await?,
            ))
        })
        .await
    }

    pub async fn delete_share(&self, id: String) -> Result<()> {
        self.with_client(|c| async move { Ok(c.delete_share(&id).await?) })
            .await
    }

    pub async fn radio_stations(&self) -> Result<Vec<RadioStation>> {
        self.with_client(|c| async move {
            Ok(c.get_internet_radio_stations()
                .await?
                .into_iter()
                .map(|r| RadioStation {
                    id: r.id,
                    name: r.name,
                    stream_url: r.stream_url,
                    home_page_url: r.home_page_url,
                })
                .collect())
        })
        .await
    }

    // --- Podcasts ---

    /// Podcast channels, with episodes if `include_episodes`.
    pub async fn podcasts(&self, include_episodes: bool) -> Result<Vec<PodcastChannel>> {
        self.with_client(|c| async move {
            Ok(c.get_podcasts(include_episodes, None)
                .await?
                .iter()
                .map(PodcastChannel::from)
                .collect())
        })
        .await
    }

    /// One channel with its episodes.
    pub async fn podcast(&self, id: String) -> Result<PodcastChannel> {
        self.with_client(|c| async move {
            c.get_podcasts(true, Some(&id))
                .await?
                .first()
                .map(PodcastChannel::from)
                .ok_or(FfiError::Server {
                    code: 70,
                    reason: "podcast not found".into(),
                })
        })
        .await
    }

    pub async fn newest_episodes(&self, count: u32) -> Result<Vec<PodcastEpisode>> {
        self.with_client(|c| async move {
            Ok(c.get_newest_podcasts(count)
                .await?
                .iter()
                .map(PodcastEpisode::from)
                .collect())
        })
        .await
    }

    pub async fn add_podcast(&self, url: String) -> Result<()> {
        self.with_client(|c| async move { Ok(c.create_podcast_channel(&url).await?) })
            .await
    }

    pub async fn delete_podcast(&self, id: String) -> Result<()> {
        self.with_client(|c| async move { Ok(c.delete_podcast_channel(&id).await?) })
            .await
    }

    /// Ask the server to download an episode.
    pub async fn download_episode(&self, id: String) -> Result<()> {
        self.with_client(|c| async move { Ok(c.download_podcast_episode(&id).await?) })
            .await
    }

    pub async fn refresh_podcasts(&self) -> Result<()> {
        self.with_client(|c| async move { Ok(c.refresh_podcasts().await?) })
            .await
    }

    // --- Jukebox ---

    /// Control playback on the server's own audio output.
    pub async fn jukebox(&self, command: JukeboxCommand) -> Result<JukeboxState> {
        self.with_client(
            |c| async move { Ok(JukeboxState::from(&c.jukebox(&command.into()).await?)) },
        )
        .await
    }

    // --- Server ---

    /// Start a library scan; returns whether a scan is running.
    pub async fn start_scan(&self) -> Result<bool> {
        self.with_client(|c| async move { Ok(c.start_scan().await?.scanning) })
            .await
    }

    pub async fn scan_running(&self) -> Result<bool> {
        self.with_client(|c| async move { Ok(c.get_scan_status().await?.scanning) })
            .await
    }

    /// Cover art image bytes; `size` in pixels (the server scales).
    pub async fn cover_art(&self, id: String, size: Option<u32>) -> Result<Vec<u8>> {
        if is_local_item(&id) {
            return self.local_cover(id, size).await;
        }
        self.with_client(|c| async move { Ok(c.get_cover_art(&id, size).await?) })
            .await
    }

    /// URL of a song's file including login data, for "open with" or sharing outside the app.
    pub fn download_url(&self, id: String) -> Result<String> {
        Ok(self.client()?.download_url(&id).to_string())
    }

    // --- Offline ---

    /// Queue songs for offline use, after the others asked for and before the favorites (see
    /// [`Infrasonic::run_downloads`]). Songs downloaded or waiting already are left out.
    /// Songs of the local library are left out: they are on the device already.
    pub fn queue_downloads(&self, songs: Vec<Song>) -> Result<()> {
        let songs: Vec<Song> = songs
            .into_iter()
            .filter(|s| !is_local_item(&s.id))
            .collect();
        let pinned = self.pinned_ids();
        self.download_queue_of_server()?
            .lock()
            .add(children(&songs), &pinned);
        self.downloads_changed();
        Ok(())
    }

    /// The favorites to keep downloaded, queued after the songs asked for. Waiting favorites
    /// that are not among `songs` leave the queue; none stops downloading favorites.
    pub fn set_favorite_downloads(&self, songs: Vec<Song>) -> Result<()> {
        let pinned = self.pinned_ids();
        self.download_queue_of_server()?
            .lock()
            .set_favorites(children(&songs), &pinned);
        self.downloads_changed();
        Ok(())
    }

    /// Take songs out of the download queue (one downloading now still finishes).
    pub fn remove_downloads(&self, ids: Vec<String>) -> Result<()> {
        self.download_queue_of_server()?.lock().remove(&ids);
        self.downloads_changed();
        Ok(())
    }

    /// Empty the download queue. Cancelling [`Infrasonic::run_downloads`] stops the song at hand.
    pub fn clear_downloads(&self) -> Result<()> {
        self.download_queue_of_server()?.lock().clear();
        self.downloads_changed();
        Ok(())
    }

    /// Queue the songs that could not be downloaded again.
    pub fn retry_downloads(&self) -> Result<()> {
        self.download_queue_of_server()?.lock().retry();
        self.downloads_changed();
        Ok(())
    }

    /// The download queue of the connected server.
    pub fn download_queue(&self) -> Result<DownloadQueue> {
        Ok(self.download_queue_of_server()?.lock().state())
    }

    /// Download the queued songs one after the other until none waits; without `favorites`
    /// (on a metered network) the favorites wait. A second call waits for the first.
    /// Cancelling the call stops the download at hand, and the song stays queued. Each song
    /// arrives as [`PlayerEvent::Pinned`], each change of the queue as
    /// [`PlayerEvent::DownloadsChanged`]; songs that fail are set aside for
    /// [`Infrasonic::retry_downloads`], not reported one by one.
    pub async fn run_downloads(&self, favorites: bool) -> Result<DownloadRun> {
        let mut task = self.download_task.lock().await;
        // The song of a cancelled run lets go of its file first.
        if let Some(t) = task.take() {
            let _ = t.await;
        }
        loop {
            let session = self.session()?;
            let queue = self.download_queue_of_server()?;
            let next = queue.lock().next(favorites);
            let Some(song) = next else {
                let empty = queue.lock().is_empty();
                return Ok(if empty {
                    DownloadRun::Done
                } else {
                    DownloadRun::WaitForWifi
                });
            };
            let id = song.id.clone();
            // Unmarked (and the change reported) at the end of this round.
            let _current = Current::new(self, queue.clone(), &id);
            let pin = task.insert(self.rt.spawn(async move { session.pin_song(song).await }));
            match AbortOnDrop(pin).await.map_err(join_error)? {
                Ok(()) => queue.lock().finish(&id, true),
                Err(Failure::Final(e)) => {
                    tracing::warn!("could not download {id}: {e}");
                    queue.lock().finish(&id, false);
                }
                Err(Failure::Again(e)) => {
                    tracing::info!("downloads wait for the server: {e}");
                    return Ok(DownloadRun::Retry);
                }
            }
        }
    }

    pub fn unpin(&self, ids: Vec<String>) -> Result<()> {
        self.session()?.unpin(&ids);
        Ok(())
    }

    /// Pinned songs of the connected server, in the order they were pinned.
    pub fn pinned(&self) -> Vec<Song> {
        self.cache().map(|c| songs(&c.pinned())).unwrap_or_default()
    }

    pub fn is_pinned(&self, id: String) -> bool {
        self.cache().is_some_and(|c| c.is_pinned(&id))
    }

    pub fn cache_usage(&self) -> CacheUsage {
        let Some(c) = self.cache() else {
            return CacheUsage {
                cached_files: 0,
                cached_bytes: 0,
                pinned_files: 0,
                pinned_bytes: 0,
            };
        };
        let (u, p) = (c.usage(), c.pinned_usage());
        CacheUsage {
            cached_files: u.files,
            cached_bytes: u.bytes,
            pinned_files: p.files,
            pinned_bytes: p.bytes,
        }
    }

    /// Delete the cached (not pinned) songs.
    pub fn clear_cache(&self) -> Result<()> {
        if let Some(c) = self.cache() {
            c.clear().map_err(|e| FfiError::Other {
                reason: e.to_string(),
            })?;
        }
        Ok(())
    }
}

/// The spectrum behind the equalizer curve.
#[uniffi::export]
impl Infrasonic {
    /// The spectrum of what plays now, in `bands` bands (at most 4096), following the music at `speed`. The first
    /// call starts listening to the output and [`Self::spectrum_stop`] ends it; call it once a frame while the
    /// spectrum is shown.
    pub fn spectrum(&self, bands: u32, speed: SpectrumSpeed) -> SpectrumLevels {
        let bands = (bands as usize).clamp(1, infrasonic_engine::spectrum::MAX_BANDS);
        let mut meter = self.meter.lock();
        if meter.as_ref().is_some_and(|m| m.spectrum.bands() != bands) {
            *meter = None;
        }
        meter
            .get_or_insert_with(|| Meter::new(&self.scope, bands))
            .read(speed)
    }

    /// Stop listening for the spectrum.
    pub fn spectrum_stop(&self) {
        *self.meter.lock() = None;
    }
}

/// The music visualizer. It renders into the Surface the app attaches through
/// `VisualizerSurface` (crates/ffi/src/android.rs) and shows what the player plays.
#[uniffi::export]
impl Infrasonic {
    /// Read presets from these collections: directories (each with `presets/` and `textures/`;
    /// missing ones are skipped) and then ZIP archives (`….zip`, laid out the same way), later
    /// ones winning. Scans them, so call it off the main thread. Returns the number of presets
    /// found.
    pub fn visualizer_set_collections(&self, roots: Vec<String>) -> u32 {
        let (zips, dirs): (Vec<PathBuf>, Vec<PathBuf>) = roots
            .into_iter()
            .map(PathBuf::from)
            .partition(|p| p.extension().is_some_and(|x| x == "zip"));
        let archives = zips
            .iter()
            .filter_map(|p| match infrasonic_visualizer::Archive::open_file(p) {
                Ok(a) => Some(Arc::new(a)),
                Err(e) => {
                    tracing::warn!("presets {}: {e}", p.display());
                    None
                }
            })
            .collect();
        let collections = infrasonic_visualizer::Collections::new(&dirs, archives);
        let n = u32::try_from(collections.len()).unwrap_or(u32::MAX);
        self.visualizer.set_collections(collections);
        n
    }

    pub fn visualizer_set_settings(&self, settings: VisualizerSettings) {
        self.visualizer.set_settings(settings.to_visualizer());
    }

    /// Draw `rgba` (`width` x `height` pixels, RGBA by rows, as high as the window and as wide or wider) under the
    /// preset's picture, as the live wallpaper does with its image; a still attach draws it alone.
    pub fn visualizer_set_backdrop(&self, width: u32, height: u32, rgba: Vec<u8>) {
        self.visualizer
            .set_backdrop(Some(infrasonic_visualizer::Image {
                width,
                height,
                rgba,
            }));
    }

    /// Lay `rgba` (premultiplied alpha) over the backdrop, from `left`, `top` to `right`, `bottom` of the window
    /// (fractions); `width` 0 takes it away.
    #[allow(clippy::too_many_arguments)]
    pub fn visualizer_set_cover(
        &self,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
    ) {
        let cover = (width > 0).then_some(infrasonic_visualizer::Image {
            width,
            height,
            rgba,
        });
        self.visualizer.set_cover(cover, [left, top, right, bottom]);
    }

    /// Where the window looks in a wider backdrop, 0 (left) to 1 (right).
    pub fn visualizer_set_scroll(&self, scroll: f32) {
        self.visualizer.set_scroll(scroll);
    }

    /// `song` plays on the TV at `position` seconds now, paused unless `playing`: the visualizer here shows it as if
    /// it played here, decoding the song itself (from the device or the cache if it is there). `None` stops that.
    pub fn visualizer_follow(&self, song: Option<Song>, position: f64, playing: bool) {
        let mut follower = self.follower.lock();
        let (Some(song), Ok(session)) = (song, self.session()) else {
            *follower = None;
            return;
        };
        if follower
            .as_ref()
            .is_none_or(|(s, _)| s.as_ptr() != Arc::as_ptr(&session))
        {
            let f = Follower::new(Arc::clone(&self.scope), session.source_provider());
            *follower = Some((Arc::downgrade(&session), f));
        }
        if let Some((_, f)) = follower.as_ref() {
            let track = infrasonic_core::track_from_child(&ss::Child::from(&song));
            f.follow(track, position, playing);
        }
    }

    /// The preset's picture alone again, without a backdrop.
    pub fn visualizer_clear_backdrop(&self) {
        self.visualizer.set_backdrop(None);
    }

    /// How opaque the preset's picture is over the backdrop, 0 to 1.
    pub fn visualizer_set_opacity(&self, opacity: f32) {
        self.visualizer.set_opacity(opacity);
    }

    /// Which presets to play, and how; a preset on screen that it skips makes way for the next.
    pub fn visualizer_set_order(&self, order: VisualizerOrder) {
        self.visualizer.set_order(order.into());
    }

    /// Blend to the next preset of the order.
    pub fn visualizer_next(&self) {
        self.visualizer.next();
    }

    /// Back to the preset before.
    pub fn visualizer_previous(&self) {
        self.visualizer.previous();
    }

    /// Blend to preset `id`, in the order or not; the order goes on after it.
    pub fn visualizer_show(&self, id: String) {
        self.visualizer.show(&id);
    }

    /// Keep the preset on screen until another one is chosen, or no longer.
    pub fn visualizer_hold(&self, on: bool) {
        self.visualizer.hold(on);
    }

    pub fn visualizer_held(&self) -> bool {
        self.visualizer.held()
    }

    /// Id of the preset on screen.
    pub fn visualizer_preset(&self) -> Option<String> {
        self.visualizer.current_preset()
    }

    /// Ids of all presets: of the collections, sorted, and the scenes.
    pub fn visualizer_presets(&self) -> Vec<String> {
        self.visualizer.presets()
    }

    /// Frames the visualizer presents per second, over the last second; 0 while it does not render.
    pub fn visualizer_fps(&self) -> f32 {
        self.visualizer.fps()
    }

    /// Auto measures this device (for a few seconds the first time): the app may say so.
    pub fn visualizer_benchmarking(&self) -> bool {
        self.visualizer.benchmarking()
    }

    /// Forget what Auto found on this device and measure it anew.
    pub fn visualizer_remeasure(&self) {
        self.visualizer.remeasure();
    }

    /// Why the visualizer stopped or could not start (no usable graphics device, ...).
    pub fn visualizer_error(&self) -> Option<String> {
        self.visualizer.error()
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! The phone as a remote for the TV (`crates/remote`): on the TV the receiver phones connect
//! to, on the phone the pairing and a [`TvRemote`] that works like the local player.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Weak};

use infrasonic_core::{Session, SessionEvent};
use infrasonic_remote::{self as remote, Request};
use parking_lot::{MappedMutexGuard, Mutex, MutexGuard};

use crate::app::{Infrasonic, PlayerCommand, read_json};
use crate::presets::PresetChange;
use crate::types::*;

/// What the TV's receiver tells the TV's app. Called on a background thread; keep it short.
#[uniffi::export(with_foreign)]
pub trait TvListener: Send + Sync {
    fn on_tv_event(&self, event: TvEvent);
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum TvEvent {
    /// Show this pairing code, a new one after wrong codes; `None`: pairing closed, after a
    /// phone paired or too many wrong codes.
    Pairing { code: Option<String> },
    /// A phone paired, connected or went; [`Infrasonic::tv_phones`] lists them.
    PhonesChanged,
    /// The paired phone `phone` hands the TV its server (an API key or a salted token, no
    /// password). The app asks the user, unless that phone handed the profile before or the TV
    /// never had a server, then saves and connects it.
    Server {
        phone: String,
        profile: ServerProfile,
    },
    /// A phone starred or skipped a preset; the library is saved, the app plays it again.
    PresetLibraryChanged,
    /// A phone asks for the visualizer over the whole screen, or for the player again.
    ShowVisualizer { on: bool },
    /// A phone puts songs on the TV to play, new ones or its own queue handed over: the app
    /// comes to the front if it may.
    PhonePlays,
    /// A phone changes the equalizer; the app reports the result with
    /// [`Infrasonic::tv_set_equalizer`].
    Equalizer { command: TvEqualizerCommand },
}

/// The TV's equalizer, as the TV's app reports it to the phones, and as they see it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct TvEqualizer {
    pub enabled: bool,
    /// The preset chosen; `None` once the bands were changed by hand.
    pub preset: Option<String>,
    pub preamp: f32,
    pub gains: Vec<f32>,
    pub presets: Vec<TvEqualizerPreset>,
    /// The output the settings are for: its kind, as the app names it, and its name. With
    /// `per_device` off they are the same for every output.
    pub output_kind: String,
    pub output: String,
    pub per_device: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TvEqualizerPreset {
    pub id: String,
    pub name: String,
    /// The apps name built-in presets by their id.
    pub built_in: bool,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum TvEqualizerCommand {
    Enable {
        on: bool,
    },
    Preset {
        id: String,
    },
    /// The preamp and one gain per band, in dB.
    Levels {
        preamp: f32,
        gains: Vec<f32>,
    },
    /// Save the bands as a preset of this name (replacing one of the same name).
    Save {
        name: String,
    },
    Delete {
        id: String,
    },
}

impl From<remote::EqualizerState> for TvEqualizer {
    fn from(s: remote::EqualizerState) -> Self {
        Self {
            enabled: s.enabled,
            preset: s.preset,
            preamp: s.preamp,
            gains: s.gains,
            presets: s
                .presets
                .into_iter()
                .map(|p| TvEqualizerPreset {
                    id: p.id,
                    name: p.name,
                    built_in: p.built_in,
                })
                .collect(),
            output_kind: s.output_kind,
            output: s.output,
            per_device: s.per_device,
        }
    }
}

impl From<TvEqualizer> for remote::EqualizerState {
    fn from(s: TvEqualizer) -> Self {
        Self {
            enabled: s.enabled,
            preset: s.preset,
            preamp: s.preamp,
            gains: s.gains,
            presets: s
                .presets
                .into_iter()
                .map(|p| remote::EqualizerPreset {
                    id: p.id,
                    name: p.name,
                    built_in: p.built_in,
                })
                .collect(),
            output_kind: s.output_kind,
            output: s.output,
            per_device: s.per_device,
        }
    }
}

impl From<remote::EqualizerCommand> for TvEqualizerCommand {
    fn from(c: remote::EqualizerCommand) -> Self {
        use remote::EqualizerCommand as E;
        match c {
            E::Enable { on } => Self::Enable { on },
            E::Preset { id } => Self::Preset { id },
            E::Levels { preamp, gains } => Self::Levels { preamp, gains },
            E::Save { name } => Self::Save { name },
            E::Delete { id } => Self::Delete { id },
        }
    }
}

impl From<TvEqualizerCommand> for remote::EqualizerCommand {
    fn from(c: TvEqualizerCommand) -> Self {
        use TvEqualizerCommand as C;
        match c {
            C::Enable { on } => Self::Enable { on },
            C::Preset { id } => Self::Preset { id },
            C::Levels { preamp, gains } => Self::Levels { preamp, gains },
            // A name the TV would not take is cut.
            C::Save { name } => Self::Save {
                name: infrasonic_text::line(&name, remote::limits::NAME),
            },
            C::Delete { id } => Self::Delete { id },
        }
    }
}

/// A name another device announces (a TV's in mDNS) as the app may show it: without what
/// [`infrasonic_text::is_hidden`] keeps out, at most as long as a name in the protocol.
#[uniffi::export]
pub fn shown_name(name: String) -> String {
    infrasonic_text::line(&name, remote::limits::NAME)
}

/// A phone the TV knows.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PairedPhone {
    pub id: String,
    pub name: String,
    /// It is connected now.
    pub connected: bool,
}

/// A TV this phone paired with. The token it connects with stays in the Rust library.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PairedTv {
    /// The id of the TV's key (in its mDNS announcement only while pairing is open).
    pub id: String,
    pub name: String,
}

/// What a TV announces in place of its name and id while pairing is closed: only a phone
/// paired with it can tell which TV it is (`crates/remote/src/discovery.rs`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TvTag {
    pub nonce: String,
    pub hash: String,
}

/// What the TV reports to the phone. Called on a background thread; keep it short.
#[uniffi::export(with_foreign)]
pub trait RemoteListener: Send + Sync {
    fn on_remote_event(&self, event: RemoteEvent);
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum RemoteEvent {
    /// As from the local player; [`TvRemote::state`] is already up to date.
    Player {
        event: PlayerEvent,
    },
    /// The queue or everything changed: read [`TvRemote::state`] and [`TvRemote::queue`].
    State,
    Visualizer {
        preset: Option<String>,
        held: bool,
    },
    /// The TV's equalizer changed; also in [`TvRemote::equalizer`].
    Equalizer {
        state: TvEqualizer,
    },
    /// A request failed on the TV, e.g. songs it could not find.
    Problem {
        message: String,
    },
    /// The connection ended; `reason` if not on purpose. Connect again for the TV's state.
    Closed {
        reason: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum TvVisualizerCommand {
    Next,
    Previous,
    Hold { on: bool },
    Show { id: String },
    Favorite { id: String, on: bool },
    Skip { id: String, on: bool },
}

/// Why the TV turned the phone away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TvRefusal {
    /// Phone and TV need the same app version.
    Version,
    /// The TV forgot this phone: pair again.
    UnknownPhone,
    PairingClosed,
    WrongCode,
    Busy,
    TooManyPhones,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum TvError {
    #[error("the TV refused: {refusal:?}")]
    Refused { refusal: TvRefusal },
    /// No connection, no answer in time, or a TV that is not the paired one.
    #[error("{reason}")]
    Network { reason: String },
    /// Not possible: no such TV, too many songs, no receiver running, ...
    #[error("{reason}")]
    Invalid { reason: String },
}

type TvResult<T> = std::result::Result<T, TvError>;

impl From<remote::Error> for TvError {
    fn from(e: remote::Error) -> Self {
        use remote::Refusal as R;
        match e {
            remote::Error::Refused(r) => Self::Refused {
                refusal: match r {
                    R::Version => TvRefusal::Version,
                    R::UnknownPhone => TvRefusal::UnknownPhone,
                    R::PairingClosed => TvRefusal::PairingClosed,
                    R::WrongCode => TvRefusal::WrongCode,
                    R::Busy => TvRefusal::Busy,
                    R::TooManyPhones => TvRefusal::TooManyPhones,
                    R::Other => TvRefusal::Other,
                },
            },
            remote::Error::Invalid(reason) => Self::Invalid { reason },
            e => Self::Network {
                reason: e.to_string(),
            },
        }
    }
}

impl From<FfiError> for TvError {
    fn from(e: FfiError) -> Self {
        Self::Invalid {
            reason: e.to_string(),
        }
    }
}

fn invalid(reason: &str) -> TvError {
    TvError::Invalid {
        reason: reason.into(),
    }
}

fn socket_address(address: &str, port: u16) -> TvResult<SocketAddr> {
    let ip: IpAddr = address
        .parse()
        .map_err(|_| invalid("the TV's address is no IP address"))?;
    Ok(SocketAddr::new(ip, port))
}

/// The TV side's link to the app: the playing session, the visualizer, the app's listener.
struct TvHost {
    app: Weak<Infrasonic>,
    listener: Arc<dyn TvListener>,
}

impl remote::Host for TvHost {
    fn session(&self) -> Option<Arc<Session>> {
        self.app.upgrade()?.session().ok()
    }

    fn visualizer(&self) -> remote::VisualizerState {
        let Some(app) = self.app.upgrade() else {
            return remote::VisualizerState::default();
        };
        remote::VisualizerState {
            preset: app.visualizer.current_preset(),
            held: app.visualizer.held(),
        }
    }

    fn visualizer_command(&self, command: remote::VisualizerCommand) {
        use remote::VisualizerCommand as V;
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let change = match command {
            V::Next => return app.visualizer.next(),
            V::Previous => return app.visualizer.previous(),
            V::Hold { on } => return app.visualizer.hold(on),
            V::Show { id } => return app.visualizer.show(&id),
            V::Favorite { id, on } => PresetChange::Favorite { id, on },
            V::Skip { id, on } => PresetChange::Skip { id, on },
        };
        app.change_preset_library(vec![change]);
        if let Err(e) = app.save_preset_library() {
            tracing::warn!("{e}");
        }
        self.listener.on_tv_event(TvEvent::PresetLibraryChanged);
    }

    fn equalizer_command(&self, command: remote::EqualizerCommand) {
        self.listener.on_tv_event(TvEvent::Equalizer {
            command: command.into(),
        });
    }

    fn show_visualizer(&self, on: bool) {
        self.listener.on_tv_event(TvEvent::ShowVisualizer { on });
    }

    fn phone_plays(&self) {
        self.listener.on_tv_event(TvEvent::PhonePlays);
    }

    fn use_server(&self, phone: &str, server: remote::ServerHandover) {
        let auth = match server.credential {
            remote::Credential::ApiKey { key } => ServerAuth::ApiKey { key: key.0 },
            remote::Credential::Token {
                username,
                token,
                salt,
            } => ServerAuth::Token {
                username,
                token: token.0,
                salt,
            },
        };
        let profile = ServerProfile {
            id: infrasonic_core::cache::server_key(&server.url, auth.username()),
            name: server.name,
            url: server.url,
            auth,
            allow_self_signed: server.allow_self_signed,
            pinned_certificate: server.pinned_certificate,
        };
        self.listener.on_tv_event(TvEvent::Server {
            phone: phone.to_string(),
            profile,
        });
    }

    fn use_library(&self, phone: &str, relay: infrasonic_subsonic::Client) {
        if let Some(app) = self.app.upgrade() {
            app.local.set_phone(phone, relay);
        }
    }

    fn library(&self, phone: &str) -> Option<infrasonic_subsonic::Client> {
        self.app.upgrade()?.local.phone(phone)
    }

    fn pairing(&self, code: Option<remote::Code>) {
        self.listener.on_tv_event(TvEvent::Pairing {
            code: code.map(|c| c.as_str().to_string()),
        });
    }

    fn phones_changed(&self) {
        self.listener.on_tv_event(TvEvent::PhonesChanged);
    }
}

/// The phone's relay: switched on with its port, and open once a TV was handed it
/// ([`Infrasonic::relay_start`]).
#[derive(Default)]
pub(crate) struct RelayState {
    on: Option<u16>,
    open: Option<Arc<remote::Relay>>,
}

/// The relay's way to the phone's server: whichever the app is connected to now.
struct PhoneUpstream(Weak<Infrasonic>);

impl remote::Upstream for PhoneUpstream {
    fn client(&self) -> Option<infrasonic_subsonic::Client> {
        Some(self.0.upgrade()?.session().ok()?.client().clone())
    }

    /// A song with a file here: what is known about it from the pinned songs or the queue.
    fn local_song(&self, id: &str) -> Option<remote::relay::LocalSong> {
        let session = self.0.upgrade()?.session().ok()?;
        let file = session.local_file(id)?;
        let song = session
            .cache()
            .and_then(|c| c.pinned().into_iter().find(|s| s.id == id))
            .or_else(|| {
                let queue = session.snapshot().queue;
                let entry = queue.iter().find(|e| e.track.id == id)?;
                Some(infrasonic_subsonic::Child::from(&Song::from(&entry.track)))
            })?;
        Some(remote::relay::LocalSong { song, file })
    }

    fn library_song(&self, id: &str) -> Option<infrasonic_subsonic::Child> {
        self.0.upgrade()?.local.song(crate::local::own(id)).ok()
    }

    fn library_file(&self, id: &str) -> Option<std::io::Result<std::fs::File>> {
        Some(self.0.upgrade()?.local.open_song(id))
    }

    fn library_cover(&self, id: &str) -> Option<Vec<u8>> {
        self.0.upgrade()?.local.cover(crate::local::own(id)).ok()
    }

    fn library_lyrics(&self, id: &str) -> Option<Vec<infrasonic_subsonic::StructuredLyrics>> {
        let lyrics = self.0.upgrade()?.local.lyrics(crate::local::own(id)).ok()?;
        Some(lyrics.iter().map(Into::into).collect())
    }
}

const TVS_FILE: &str = "remote/tvs.json";
/// The relay's key, certificate and the hashes of the TVs' tokens.
const RELAY_DIR: &str = "remote/relay";

/// On the TV.
#[uniffi::export]
impl Infrasonic {
    /// Let paired phones control this player, on `port` (0: any free port). Returns the port,
    /// for the mDNS announcement. A receiver that runs already is replaced.
    pub async fn tv_start(
        self: Arc<Self>,
        name: String,
        port: u16,
        listener: Arc<dyn TvListener>,
    ) -> TvResult<u16> {
        // From now on a TV, also once the receiver stopped: phones' items stay theirs.
        self.is_tv.store(true, std::sync::atomic::Ordering::Relaxed);
        let host = Arc::new(TvHost {
            app: Arc::downgrade(&self),
            listener,
        });
        let dir = self.data_dir.join("tv");
        let addr = SocketAddr::from(([0, 0, 0, 0], port));
        let receiver = self
            .run_with(async move {
                remote::Receiver::start(addr, &dir, &name, host)
                    .await
                    .map_err(TvError::from)
            })
            .await?;
        let port = receiver.port();
        *self.tv.write() = Some(Arc::new(receiver));
        Ok(port)
    }

    /// Stop receiving phones; connected ones are dropped.
    pub fn tv_stop(&self) {
        self.tv.write().take();
    }

    /// The id of this TV's key, which paired phones know it by; `None` when not receiving.
    pub fn tv_id(&self) -> Option<String> {
        Some(self.tv.read().as_ref()?.id().to_string())
    }

    /// A fresh tag to announce this TV with while pairing is closed; `None` when not receiving.
    pub fn tv_tag(&self) -> Option<TvTag> {
        let tag = self.tv.read().as_ref()?.tag().ok()?;
        Some(TvTag {
            nonce: tag.nonce,
            hash: tag.hash,
        })
    }

    /// Let one phone pair; returns the code to show.
    pub fn tv_open_pairing(&self) -> TvResult<String> {
        let tv = self.tv.read();
        let tv = tv
            .as_ref()
            .ok_or_else(|| invalid("the TV is not receiving"))?;
        Ok(tv.open_pairing()?.as_str().to_string())
    }

    pub fn tv_close_pairing(&self) {
        if let Some(tv) = self.tv.read().as_ref() {
            tv.close_pairing();
        }
    }

    pub fn tv_phones(&self) -> Vec<PairedPhone> {
        let Some(tv) = self.tv.read().clone() else {
            return Vec::new();
        };
        tv.phones()
            .into_iter()
            .map(|p| PairedPhone {
                connected: tv.is_connected(&p.id),
                id: p.id,
                // Older builds kept names that were only stripped of control characters.
                name: infrasonic_text::line(&p.name, remote::limits::NAME),
            })
            .collect()
    }

    /// The equalizer as the app has it now, for the phones; after every change.
    pub fn tv_set_equalizer(&self, state: TvEqualizer) {
        if let Some(tv) = self.tv.read().as_ref() {
            tv.set_equalizer(state.into());
        }
    }

    /// Forget a phone; it is disconnected and has to pair again.
    pub fn tv_forget_phone(&self, id: String) -> TvResult<()> {
        let tv = self.tv.read().clone();
        let tv = tv.ok_or_else(|| invalid("the TV is not receiving"))?;
        Ok(tv.forget(&id)?)
    }
}

/// What a TV's pairing link says.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TvLink {
    pub address: String,
    pub port: u16,
    /// The id of the TV's key: pair with [`Infrasonic::remote_pair`]'s `expected_id`.
    pub id: String,
    pub code: String,
}

/// The protocol versions this app speaks as a TV, as it announces them (`1-2`).
#[uniffi::export]
pub fn tv_protocol_versions() -> String {
    remote::VERSIONS.to_string()
}

/// The pairing link in `link` (from a QR code), if it is one.
#[uniffi::export]
pub fn remote_parse_link(link: String) -> Option<TvLink> {
    remote::Link::parse(&link).map(|l| TvLink {
        address: l.addr.ip().to_string(),
        port: l.addr.port(),
        id: l.id,
        code: l.code.as_str().to_string(),
    })
}

/// A QR code: `size` × `size` modules, row by row, `true` dark. Draw a quiet zone of four
/// modules around it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QrCode {
    pub size: u32,
    pub modules: Vec<bool>,
}

/// `text` as a QR code; `None` if it is too long for one.
#[uniffi::export]
pub fn qr_code(text: String) -> Option<QrCode> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    Some(QrCode {
        size: code.width() as u32,
        modules: code
            .to_colors()
            .into_iter()
            .map(|c| c == qrcode::Color::Dark)
            .collect(),
    })
}

/// On the TV: its pairing link.
#[uniffi::export]
impl Infrasonic {
    /// The link for the TV's QR code: this TV at `address` with the pairing `code`. Only for an
    /// address of a home network, the only links a phone takes.
    pub fn tv_pairing_link(&self, address: String, code: String) -> TvResult<String> {
        let tv = self.tv.read().clone();
        let tv = tv.ok_or_else(|| invalid("the TV is not receiving"))?;
        let addr = socket_address(&address, tv.port())?;
        // A phone takes only links into a home network.
        if !remote::relay::in_home_network(addr.ip()) {
            return Err(invalid("the address is not in a home network"));
        }
        let link = remote::Link {
            addr,
            id: tv.id().to_string(),
            code: remote::Code::parse(&code).ok_or_else(|| invalid("the code has six digits"))?,
        };
        Ok(link.to_uri())
    }
}

/// On the phone.
#[uniffi::export]
impl Infrasonic {
    /// Pair with the TV at `address` (an IP address, no host name) and `port`, with the code
    /// it shows. With `expected_id` (from its pairing link) only the TV with that key.
    pub async fn remote_pair(
        &self,
        address: String,
        port: u16,
        code: String,
        phone_name: String,
        expected_id: Option<String>,
    ) -> TvResult<PairedTv> {
        let addr = socket_address(&address, port)?;
        let code = remote::Code::parse(&code).ok_or_else(|| invalid("the code has six digits"))?;
        let tv = self
            .run_with(async move {
                remote::pair(addr, &code, &phone_name, expected_id.as_deref())
                    .await
                    .map_err(TvError::from)
            })
            .await?;
        let mut tvs = self.stored_tvs();
        tvs.retain(|t| t.id != tv.id);
        tvs.push(tv.clone());
        self.store_tvs(&tvs)?;
        Ok(PairedTv {
            id: tv.id,
            name: tv.name,
        })
    }

    /// The TVs this phone paired with.
    pub fn remote_tvs(&self) -> Vec<PairedTv> {
        self.stored_tvs()
            .into_iter()
            .map(|t| PairedTv {
                id: t.id,
                name: t.name,
            })
            .collect()
    }

    /// The paired TV that announced itself with `tag`, if it is one of this phone's.
    pub fn remote_find_tv(&self, tag: TvTag) -> Option<PairedTv> {
        let tag = remote::Tag {
            nonce: tag.nonce,
            hash: tag.hash,
        };
        tag.find(&self.stored_tvs()).map(|t| PairedTv {
            id: t.id.clone(),
            name: t.name.clone(),
        })
    }

    /// Forget a TV; pairing with it again needs a new code. It reaches nothing through the
    /// relay any more.
    pub fn remote_forget_tv(&self, id: String) -> TvResult<()> {
        match self.relay.read().open.as_ref() {
            Some(relay) => relay.revoke(&id)?,
            None => remote::relay::revoke(&self.data_dir.join(RELAY_DIR), &id)?,
        }
        let mut tvs = self.stored_tvs();
        tvs.retain(|t| t.id != id);
        self.store_tvs(&tvs)
    }

    /// Connect to the paired TV `id` at `address` and `port`. The TV's state is there when
    /// this returns; `listener` hears what changes.
    pub async fn remote_connect(
        &self,
        id: String,
        address: String,
        port: u16,
        listener: Arc<dyn RemoteListener>,
    ) -> TvResult<Arc<TvRemote>> {
        let addr = socket_address(&address, port)?;
        let tv = self
            .stored_tvs()
            .into_iter()
            .find(|t| t.id == id)
            .ok_or_else(|| invalid("this phone is not paired with that TV"))?;
        let (connection, updates) = self
            .run_with(async move { remote::connect(addr, &tv).await.map_err(TvError::from) })
            .await?;
        forward_updates(updates, listener);
        Ok(Arc::new(TvRemote {
            tv: id,
            connection: Mutex::new(Some(connection)),
        }))
    }

    /// Pass the phone's server on to paired TVs in the LAN, on `port` (0: any free port), for
    /// a server the TVs cannot reach themselves (e.g. one in a tailnet). The app keeps it
    /// switched on in a foreground service. Nothing listens yet: the relay opens when the phone
    /// hands a TV it over their authenticated connection, and answers only such TVs
    /// ([`remote::Relay::admit`]). Returns `port`; a relay that is open already is closed.
    pub async fn relay_start(self: Arc<Self>, port: u16) -> TvResult<u16> {
        *self.relay.write() = RelayState {
            on: Some(port),
            open: None,
        };
        Ok(port)
    }

    /// Stop passing the server on; the TVs keep their tokens for the next start.
    pub fn relay_stop(&self) {
        *self.relay.write() = RelayState::default();
    }

    /// Whether the relay is switched on, open or not.
    pub fn relay_running(&self) -> bool {
        self.relay.read().on.is_some()
    }

    /// Close the relay and forget the TVs it answered, but leave it switched on: the phone is
    /// in another network now, where no TV of its own has been reached yet.
    pub fn relay_close(&self) {
        self.relay.write().open.take();
    }

    /// The port the relay listens on, while it is open.
    pub fn relay_port(&self) -> Option<u16> {
        self.relay.read().open.as_ref().map(|r| r.port())
    }

    /// Hand the connected TV this phone's server through the relay: the TV gets the phone's
    /// address, a new token for the relay only and the relay's certificate to pin. The
    /// server's credentials stay on the phone.
    pub fn remote_use_relay(self: Arc<Self>, remote: Arc<TvRemote>) -> TvResult<()> {
        let (relay, addr) = self.relay_for(&remote)?;
        let name = self.session()?.profile_name().to_string();
        let token = relay.grant(&remote.tv)?;
        remote.send(Request::UseServer {
            server: remote::ServerHandover {
                name,
                url: format!("https://{addr}"),
                credential: remote::Credential::ApiKey { key: token },
                allow_self_signed: true,
                pinned_certificate: Some(relay.certificate().to_string()),
            },
        })
    }

    /// Let the connected TV play the songs of this phone's local library through the relay,
    /// also while the phone has no server: the TV gets a token for the library alone.
    pub fn remote_use_library(self: Arc<Self>, remote: Arc<TvRemote>) -> TvResult<()> {
        let (relay, addr) = self.relay_for(&remote)?;
        let key = relay.grant_library(&remote.tv)?;
        remote.send(Request::UseLibrary {
            library: remote::LibraryHandover {
                url: format!("https://{addr}"),
                key,
                certificate: relay.certificate().to_string(),
            },
        })
    }
}

impl Infrasonic {
    /// The address and the relay to hand the connected TV. The TV proved its pinned key on
    /// this connection, so it is in the phone's network: the relay opens on the phone's address
    /// of this connection, if it is not open there yet, and answers the TV's address.
    fn relay_for(
        self: &Arc<Self>,
        remote: &TvRemote,
    ) -> TvResult<(Arc<remote::Relay>, SocketAddr)> {
        let (local, tv) = {
            let c = remote.connection.lock();
            let c = c
                .as_ref()
                .ok_or_else(|| invalid("the connection to the TV is closed"))?;
            (c.local_addr(), c.peer_addr())
        };
        let relay = self.open_relay(local.ip())?;
        relay.admit(tv.ip());
        Ok((relay.clone(), SocketAddr::new(local.ip(), relay.port())))
    }

    /// The relay, listening on `here` only, the phone's address in the TV's network: on its
    /// port, or any free one if something else holds it. A relay open on another address (the
    /// phone is in another network now, also behind a VPN that stays the default network) is
    /// closed with the TVs it answered.
    fn open_relay(self: &Arc<Self>, here: IpAddr) -> TvResult<Arc<remote::Relay>> {
        let mut state = self.relay.write();
        let port = state
            .on
            .ok_or_else(|| invalid("the relay is not running"))?;
        if let Some(relay) = state.open.as_ref().filter(|r| r.address() == here) {
            return Ok(relay.clone());
        }
        state.open = None;
        let dir = self.data_dir.join(RELAY_DIR);
        let open = |port: u16| {
            let upstream = Arc::new(PhoneUpstream(Arc::downgrade(self)));
            let _runtime = self.rt.enter();
            remote::Relay::open(SocketAddr::new(here, port), &dir, upstream)
        };
        let relay = Arc::new(
            open(port)
                .or_else(|e| if port == 0 { Err(e) } else { open(0) })
                .map_err(TvError::from)?,
        );
        state.open = Some(relay.clone());
        Ok(relay)
    }

    fn stored_tvs(&self) -> Vec<remote::PairedTv> {
        let mut tvs: Vec<remote::PairedTv> =
            read_json(&self.data_dir.join(TVS_FILE)).unwrap_or_default();
        // Older builds kept names that were only stripped of control characters.
        for tv in &mut tvs {
            tv.name = infrasonic_text::line(&tv.name, remote::limits::NAME);
        }
        tvs
    }

    fn store_tvs(&self, tvs: &[remote::PairedTv]) -> TvResult<()> {
        remote::save_json(&self.data_dir.join(TVS_FILE), &tvs).map_err(|e| TvError::Invalid {
            reason: format!("cannot keep the TVs: {e}"),
        })
    }
}

/// Deliver what the TV reports from a thread of its own, like the local player's events.
fn forward_updates(
    mut updates: tokio::sync::mpsc::Receiver<remote::Update>,
    listener: Arc<dyn RemoteListener>,
) {
    let _ = std::thread::Builder::new()
        .name("infrasonic-remote".into())
        .spawn(move || {
            while let Some(update) = updates.blocking_recv() {
                let event = match update {
                    remote::Update::Event(e) => {
                        match PlayerEvent::from_session(SessionEvent::Engine(e)) {
                            Some(event) => RemoteEvent::Player { event },
                            None => continue,
                        }
                    }
                    remote::Update::State => RemoteEvent::State,
                    remote::Update::Visualizer(v) => RemoteEvent::Visualizer {
                        preset: v.preset,
                        held: v.held,
                    },
                    remote::Update::Equalizer(state) => RemoteEvent::Equalizer {
                        state: state.into(),
                    },
                    remote::Update::Problem(message) => RemoteEvent::Problem { message },
                    remote::Update::Closed(reason) => RemoteEvent::Closed { reason },
                };
                listener.on_remote_event(event);
            }
        });
}

/// A connection to a TV: commands go there, its state comes from there.
#[derive(Debug, uniffi::Object)]
pub struct TvRemote {
    /// The id of the TV's key.
    tv: String,
    connection: Mutex<Option<remote::Connection>>,
}

impl TvRemote {
    fn connection(&self) -> TvResult<MappedMutexGuard<'_, remote::Connection>> {
        MutexGuard::try_map(self.connection.lock(), Option::as_mut)
            .map_err(|_| invalid("the connection to the TV is closed"))
    }

    fn send(&self, request: Request) -> TvResult<()> {
        Ok(self.connection()?.send(request)?)
    }

    fn snapshot(&self) -> remote::TvState {
        self.connection
            .lock()
            .as_ref()
            .map(remote::Connection::state)
            .unwrap_or_default()
    }
}

#[uniffi::export]
impl TvRemote {
    pub fn command(&self, command: PlayerCommand) -> TvResult<()> {
        self.send(Request::Command {
            command: command.into(),
        })
    }

    /// Replace the TV's queue with these songs and play from `start`. A long list goes in
    /// pieces and loses songs at its ends ([`remote::Connection::play`]).
    pub fn play(&self, ids: Vec<String>, start: u32) -> TvResult<()> {
        self.connection()?.play(&ids, start as usize)?;
        Ok(())
    }

    /// Replace the TV's queue without playing, at `position` seconds of `start`.
    pub fn set_queue(&self, ids: Vec<String>, start: u32, position: f64) -> TvResult<()> {
        self.send(Request::SetQueue {
            ids,
            start,
            position,
        })
    }

    /// Hand this phone's queue to the TV: `ids` at `position` seconds of `index`, playing if
    /// `play`. A queue longer than the TV takes loses songs at its ends.
    pub fn hand_over(
        &self,
        ids: Vec<String>,
        index: u32,
        position: f64,
        play: bool,
    ) -> TvResult<()> {
        self.connection()?
            .hand_over(&ids, index as usize, position, play)?;
        Ok(())
    }

    /// Add songs at the end of the TV's queue, as many as it takes.
    pub fn enqueue(&self, ids: Vec<String>) -> TvResult<()> {
        self.connection()?.enqueue(&ids, false)?;
        Ok(())
    }

    /// Add songs after the TV's current song, as many as its queue takes.
    pub fn enqueue_next(&self, ids: Vec<String>) -> TvResult<()> {
        self.connection()?.enqueue(&ids, true)?;
        Ok(())
    }

    pub fn visualizer(&self, command: TvVisualizerCommand) -> TvResult<()> {
        use remote::VisualizerCommand as V;
        let command = match command {
            TvVisualizerCommand::Next => V::Next,
            TvVisualizerCommand::Previous => V::Previous,
            TvVisualizerCommand::Hold { on } => V::Hold { on },
            TvVisualizerCommand::Show { id } => V::Show { id },
            TvVisualizerCommand::Favorite { id, on } => V::Favorite { id, on },
            TvVisualizerCommand::Skip { id, on } => V::Skip { id, on },
        };
        self.send(Request::Visualizer { command })
    }

    /// Change the TV's equalizer.
    pub fn equalizer(&self, command: TvEqualizerCommand) -> TvResult<()> {
        self.send(Request::Equalizer {
            command: command.into(),
        })
    }

    /// The TV's equalizer; `None` until it reports one (an older app never does).
    pub fn equalizer_state(&self) -> Option<TvEqualizer> {
        self.snapshot().equalizer.map(Into::into)
    }

    /// Show the visualizer over the TV's screen, or its player again.
    pub fn show_visualizer(&self, on: bool) -> TvResult<()> {
        self.send(Request::ShowVisualizer { on })
    }

    /// Hand the TV this server. Only an API key or a salted token go; a profile that needs
    /// the password is refused, the TV logs in itself then.
    pub fn use_server(&self, profile: ServerProfile) -> TvResult<()> {
        let credential = match profile.auth {
            ServerAuth::ApiKey { key } => remote::Credential::ApiKey {
                key: remote::wire::Secret(key),
            },
            ServerAuth::Token {
                username,
                token,
                salt,
            } => remote::Credential::Token {
                username,
                token: remote::wire::Secret(token),
                salt,
            },
            ServerAuth::Plain { .. } => {
                return Err(invalid("this server needs the password; log in on the TV"));
            }
        };
        self.send(Request::UseServer {
            server: remote::ServerHandover {
                name: profile.name,
                url: profile.url,
                credential,
                allow_self_signed: profile.allow_self_signed,
                pinned_certificate: profile.pinned_certificate,
            },
        })
    }

    pub fn state(&self) -> PlayerState {
        PlayerState::from(&self.snapshot().snapshot)
    }

    pub fn queue(&self) -> Vec<QueueItem> {
        self.snapshot()
            .snapshot
            .queue
            .iter()
            .map(QueueItem::from)
            .collect()
    }

    /// Name of the server the TV plays from, if it has one.
    pub fn server(&self) -> Option<String> {
        self.snapshot().server
    }

    pub fn visualizer_preset(&self) -> Option<String> {
        self.snapshot().visualizer.preset
    }

    pub fn visualizer_held(&self) -> bool {
        self.snapshot().visualizer.held
    }

    pub fn tv_name(&self) -> String {
        self.connection
            .lock()
            .as_ref()
            .map(remote::Connection::tv_name)
            .unwrap_or_default()
    }

    pub fn is_connected(&self) -> bool {
        self.connection
            .lock()
            .as_ref()
            .is_some_and(remote::Connection::is_open)
    }

    /// End the connection once what was sent is out, e.g. a last pause. (Not `close`: Kotlin
    /// objects of UniFFI have that already.)
    pub fn disconnect(&self) {
        if let Some(c) = self.connection.lock().take() {
            c.close();
        }
    }
}

impl From<PlayerCommand> for remote::Command {
    fn from(c: PlayerCommand) -> Self {
        match c {
            PlayerCommand::Play => Self::Play,
            PlayerCommand::Pause => Self::Pause,
            PlayerCommand::TogglePause => Self::TogglePause,
            PlayerCommand::Stop => Self::Stop,
            PlayerCommand::Next => Self::Next,
            PlayerCommand::Previous => Self::Previous,
            PlayerCommand::Seek { seconds } => Self::Seek { seconds },
            PlayerCommand::SeekBy { seconds } => Self::SeekBy { seconds },
            PlayerCommand::PlayIndex { index } => Self::PlayIndex { index },
            PlayerCommand::Remove { index } => Self::Remove { index },
            PlayerCommand::Move { from, to } => Self::Move { from, to },
            PlayerCommand::Clear => Self::Clear,
            PlayerCommand::Shuffle => Self::Shuffle,
            PlayerCommand::SetRepeat { repeat } => Self::SetRepeat {
                repeat: infrasonic_engine::RepeatMode::from(repeat).into(),
            },
            PlayerCommand::SetVolume { volume } => Self::SetVolume { volume },
        }
    }
}

#[cfg(test)]
mod shown_name_tests {
    use super::*;

    #[test]
    fn a_name_from_the_network_is_shown_without_what_turns_it_around() {
        assert_eq!(
            shown_name("Living\u{202e}VT moor\u{1b}[2J".into()),
            "LivingVT moor[2J"
        );
        assert_eq!(shown_name("x".repeat(100)).len(), remote::limits::NAME);
    }

    #[test]
    fn a_name_is_cut_by_characters_never_inside_one() {
        // Each of these is two UTF-16 units in Kotlin, one character here.
        let cut = shown_name("\u{1f3b5}".repeat(100));
        assert_eq!(cut.chars().count(), remote::limits::NAME);
        assert!(cut.chars().all(|c| c == '\u{1f3b5}'));
    }

    #[test]
    fn a_name_of_hidden_characters_only_is_empty() {
        // The apps then send the device's model instead (TvControl.kt, TvReceiver.kt).
        assert_eq!(shown_name("\u{202e}\u{1b}\u{2066}".into()), "");
    }
}

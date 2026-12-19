// SPDX-License-Identifier: GPL-3.0-only
//! The messages between phone and TV, and how they travel: a frame is a 4-byte big-endian
//! length and that many bytes of JSON.
//!
//! Before the TV knows the phone, the phone sends a [`Hello`] and the TV answers with an
//! [`Answer`]. Afterwards the phone sends [`Request`]s and the TV [`Message`]s. Kinds a side
//! does not know yet arrive as `Unsupported` / `Unknown` instead of breaking the connection,
//! so that a newer phone can talk to an older TV, and so do events and values of the TV's
//! engine ([`Event`], [`Snapshot`]).
//!
//! # Versions
//!
//! Each side speaks a range of protocol versions ([`crate::VERSIONS`]). The phone's hello says
//! the oldest it speaks as `version` and the newest as `newest`; a hello without `newest`, that
//! of a phone of version 1, speaks only `version`. The TV answers with the newest version both
//! speak in its welcome, or refuses with [`Refusal::Version`] if there is none, and from then on
//! sends that phone only what its version reads ([`Event::since`]). A TV of version 1 checks
//! only `version`, which stays 1 as long as phones speak version 1.
//!
//! What needs a new version: a change that a side of an older version would misread, such as
//! a field that changes its meaning or a request that an older TV must not ignore. What does
//! not: a new message, request, event or value (from version 2 on a side skips it), or a new
//! field with a default. A new version raises [`crate::VERSIONS`]`.newest` and says in its list
//! what it brings; what older phones must not get carries the version in [`Event::since`] or a
//! check like it.
//!
//! Phones of version 1 skip new messages but no new event and no new value of [`PlayState`] or
//! [`RepeatMode`]. New events reach them only through [`Event::since`]. A new value of the
//! engine is mapped to one version 1 knows as long as version 1 is spoken, because the TV
//! writes a state once for all its phones; the wire gets the new value once version 1 is no
//! longer spoken (`compat_tests.rs` checks that every value the engine can have reads in
//! version 1). `crates/remote/src/compat_tests.rs` keeps the types of the oldest version spoken,
//! frozen, and checks that they read what the TV sends them.
//!
//! Phones and TVs of version 1 sent the engine's types unchanged and fail on anything they do
//! not know. A TV of version 2 sends them what they read: the same JSON, without `Unplayable`
//! events (a phone of version 1 shows the `Error` before one all the same). A phone of version
//! 2 reads a TV of version 1 as it is.

mod playback;

pub use playback::{Event, PlayState, QueueEntry, RepeatMode, Skipped, Snapshot, Track};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

use crate::{Error, Result, limits};

/// A message that travels in a frame. [`Wire::decode`] checks the limits a peer must keep.
pub trait Wire: Serialize + DeserializeOwned {
    /// Why this message breaks the limits, if it does.
    fn check(&self) -> Result<(), String> {
        Ok(())
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        let m: Self = serde_json::from_slice(bytes).map_err(|e| Error::Protocol(e.to_string()))?;
        m.check().map_err(Error::Protocol)?;
        Ok(m)
    }

    /// The frame: length and JSON.
    fn encode(&self) -> Result<Vec<u8>> {
        let mut out = vec![0u8; 4];
        serde_json::to_writer(&mut out, self).map_err(|e| Error::Protocol(e.to_string()))?;
        let len = u32::try_from(out.len() - 4)
            .map_err(|_| Error::Protocol("message too large".into()))?;
        out[..4].copy_from_slice(&len.to_be_bytes());
        Ok(out)
    }
}

/// Read one frame of at most `max` bytes.
pub(crate) async fn read<R: AsyncRead + Unpin>(r: &mut R, max: usize) -> Result<Vec<u8>> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len).await.map_err(closed)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > max {
        return Err(Error::Protocol(format!(
            "a frame of {len} bytes, more than {max}"
        )));
    }
    let mut frame = vec![0u8; len];
    r.read_exact(&mut frame).await.map_err(closed)?;
    Ok(frame)
}

pub(crate) async fn read_message<T: Wire, R: AsyncRead + Unpin>(
    r: &mut R,
    max: usize,
) -> Result<T> {
    T::decode(&read(r, max).await?)
}

/// Write an encoded frame.
pub(crate) async fn write<W: AsyncWrite + Unpin>(w: &mut W, frame: &[u8]) -> Result<()> {
    w.write_all(frame).await?;
    w.flush().await?;
    Ok(())
}

pub(crate) async fn write_message<T: Wire, W: AsyncWrite + Unpin>(w: &mut W, m: &T) -> Result<()> {
    write(w, &m.encode()?).await
}

fn closed(e: std::io::Error) -> Error {
    if e.kind() == std::io::ErrorKind::UnexpectedEof {
        Error::Closed
    } else {
        Error::Io(e)
    }
}

// --- Before the TV knows the phone ---

/// The phone's first message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Hello {
    /// A paired phone: the id and token it got when pairing. `version` and `newest`: the oldest
    /// and the newest protocol version the phone speaks (see [Versions](self#versions)).
    Hello {
        version: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        newest: Option<u32>,
        phone: String,
        token: Secret,
    },
    /// A phone that wants to pair: its name and the first SPAKE2 message (hex).
    Pair {
        version: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        newest: Option<u32>,
        #[serde(deserialize_with = "shown")]
        name: String,
        spake: String,
    },
    /// The phone's proof that it used the TV's code (hex MAC); after [`Answer::Challenge`].
    Confirm { mac: String },
}

impl Wire for Hello {
    fn check(&self) -> Result<(), String> {
        match self {
            Self::Hello { phone, token, .. } => {
                check_hex(phone, 16)?;
                check_hex(&token.0, 32)
            }
            Self::Pair { name, spake, .. } => {
                check_name(name)?;
                check_len("spake", spake, 128)
            }
            Self::Confirm { mac } => check_hex(mac, 32),
        }
    }
}

/// The TV's answers before a phone is in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Answer {
    /// The phone is in, speaking protocol `version`; what the TV plays now.
    Welcome {
        version: u32,
        /// The TV's name.
        #[serde(deserialize_with = "shown")]
        tv: String,
        state: State,
    },
    /// The TV's SPAKE2 message (hex).
    Challenge {
        spake: String,
    },
    /// Pairing worked: the TV's proof (hex MAC), and the id and token the phone says hello with.
    Paired {
        mac: String,
        phone: String,
        token: Secret,
        #[serde(deserialize_with = "shown")]
        tv: String,
    },
    Refused {
        reason: Refusal,
    },
}

impl Wire for Answer {
    fn check(&self) -> Result<(), String> {
        match self {
            Self::Welcome { tv, state, .. } => {
                check_name(tv)?;
                state.check()
            }
            Self::Challenge { spake } => check_len("spake", spake, 128),
            Self::Paired {
                mac,
                phone,
                token,
                tv,
            } => {
                check_hex(mac, 32)?;
                check_hex(phone, 16)?;
                check_hex(&token.0, 32)?;
                check_name(tv)
            }
            Self::Refused { .. } => Ok(()),
        }
    }
}

/// Why the TV turned a phone away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// The phone and the TV speak no version of the protocol in common: update both apps.
    Version,
    /// The TV does not know this phone (any more): pair again.
    UnknownPhone,
    /// The TV is not pairing now.
    PairingClosed,
    WrongCode,
    /// Too many phones at once.
    Busy,
    /// The TV keeps no more phones; forget one on the TV.
    TooManyPhones,
    #[serde(other)]
    Other,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Version => "the apps on the phone and the TV are too far apart; update both",
            Self::UnknownPhone => "the TV does not know this phone; pair again",
            Self::PairingClosed => "the TV is not pairing",
            Self::WrongCode => "wrong code",
            Self::Busy => "too many phones are connected",
            Self::TooManyPhones => "the TV keeps no more phones",
            Self::Other => "refused",
        })
    }
}

// --- From a paired phone ---

/// What a paired phone asks of the TV.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// Still there; the TV answers [`Message::Pong`].
    Ping,
    Command {
        command: Command,
    },
    /// Replace the queue with these songs and play from `start`.
    Play {
        ids: Vec<String>,
        start: u32,
    },
    /// Replace the queue without playing, at `position` seconds of `start` (a handover).
    SetQueue {
        ids: Vec<String>,
        start: u32,
        position: f64,
    },
    Enqueue {
        ids: Vec<String>,
    },
    /// Insert after the current song.
    EnqueueNext {
        ids: Vec<String>,
    },
    Visualizer {
        command: VisualizerCommand,
    },
    /// Show the visualizer over the TV's screen, or the player again.
    ShowVisualizer {
        on: bool,
    },
    /// Use this server from now on; the TV's app decides.
    UseServer {
        server: ServerHandover,
    },
    /// The songs of the phone's local library come from its relay ([`crate::relay`]).
    UseLibrary {
        library: LibraryHandover,
    },
    /// Change the TV's equalizer.
    Equalizer {
        command: EqualizerCommand,
    },
    /// A request of a newer app.
    #[serde(other)]
    Unsupported,
}

impl Wire for Request {
    fn check(&self) -> Result<(), String> {
        match self {
            Self::Play { ids, .. }
            | Self::SetQueue { ids, .. }
            | Self::Enqueue { ids }
            | Self::EnqueueNext { ids } => check_ids(ids),
            Self::Visualizer { command } => command.check(),
            Self::UseServer { server } => server.check(),
            Self::UseLibrary { library } => library.check(),
            Self::Equalizer { command } => command.check(),
            Self::Ping | Self::Command { .. } | Self::ShowVisualizer { .. } | Self::Unsupported => {
                Ok(())
            }
        }
    }
}

/// Playback commands: those of the engine that carry no songs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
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
        repeat: RepeatMode,
    },
    /// 0–100.
    SetVolume {
        volume: u8,
    },
}

impl Command {
    /// The engine's command; `None` for a repeat mode of a newer app.
    pub fn into_engine(self) -> Option<infrasonic_engine::Command> {
        use infrasonic_engine::Command as E;
        Some(match self {
            Command::Play => E::Play,
            Command::Pause => E::Pause,
            Command::TogglePause => E::TogglePause,
            Command::Stop => E::Stop,
            Command::Next => E::Next,
            Command::Previous => E::Previous,
            Command::Seek { seconds } => E::Seek(seconds.max(0.0)),
            Command::SeekBy { seconds } => E::SeekBy(seconds),
            Command::PlayIndex { index } => E::PlayIndex(index as usize),
            Command::Remove { index } => E::Remove(index as usize),
            Command::Move { from, to } => E::Move {
                from: from as usize,
                to: to as usize,
            },
            Command::Clear => E::Clear,
            Command::Shuffle => E::Shuffle,
            Command::SetRepeat { repeat } => E::SetRepeat(repeat.known()?),
            Command::SetVolume { volume } => E::SetVolume(volume.min(100)),
        })
    }
}

/// The visualizer on the TV.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VisualizerCommand {
    Next,
    Previous,
    /// Keep the preset on screen, or no longer.
    Hold {
        on: bool,
    },
    Show {
        id: String,
    },
    Favorite {
        id: String,
        on: bool,
    },
    /// Never play this preset again, or again.
    Skip {
        id: String,
        on: bool,
    },
}

impl VisualizerCommand {
    fn check(&self) -> Result<(), String> {
        match self {
            Self::Show { id } | Self::Favorite { id, .. } | Self::Skip { id, .. } => {
                check_len("preset", id, limits::ID_LEN)
            }
            Self::Next | Self::Previous | Self::Hold { .. } => Ok(()),
        }
    }
}

/// The visualizer as the TV shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualizerState {
    /// Id of the preset on screen.
    pub preset: Option<String>,
    pub held: bool,
}

/// A change of the TV's equalizer, which keeps its settings for the output it plays on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EqualizerCommand {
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
        #[serde(deserialize_with = "shown")]
        name: String,
    },
    /// Delete a saved preset.
    Delete {
        id: String,
    },
}

impl EqualizerCommand {
    fn check(&self) -> Result<(), String> {
        match self {
            Self::Preset { id } | Self::Delete { id } => check_len("preset", id, limits::ID_LEN),
            Self::Levels { preamp, gains } => check_bands(*preamp, gains),
            Self::Save { name } => check_name(name),
            Self::Enable { .. } => Ok(()),
        }
    }
}

/// The TV's equalizer as its app reports it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EqualizerState {
    pub enabled: bool,
    /// The preset chosen; `None` once the bands were changed by hand.
    pub preset: Option<String>,
    pub preamp: f32,
    pub gains: Vec<f32>,
    pub presets: Vec<EqualizerPreset>,
    /// The output the settings are for, as the TV's app names its kind, and its name; with
    /// `per_device` off they are the same for every output.
    #[serde(deserialize_with = "shown")]
    pub output_kind: String,
    #[serde(deserialize_with = "shown")]
    pub output: String,
    pub per_device: bool,
}

/// A preset of the TV's equalizer; the apps name built-in ones by their id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EqualizerPreset {
    pub id: String,
    #[serde(deserialize_with = "shown")]
    pub name: String,
    pub built_in: bool,
}

impl EqualizerState {
    /// Within the limits a phone checks: what does not fit is cut, so that a TV with a long
    /// preset name or very many presets stays reachable.
    pub fn limited(mut self) -> Self {
        let name = |s: &str| infrasonic_text::line(s, limits::NAME);
        self.presets.retain(|p| p.id.len() <= limits::ID_LEN);
        self.presets.truncate(limits::EQ_PRESETS);
        for p in &mut self.presets {
            p.name = name(&p.name);
        }
        self.output = name(&self.output);
        self.output_kind = name(&self.output_kind);
        if self
            .preset
            .as_ref()
            .is_some_and(|p| p.len() > limits::ID_LEN)
        {
            self.preset = None;
        }
        self.gains.resize(limits::EQ_BANDS, 0.0);
        self
    }

    fn check(&self) -> Result<(), String> {
        check_bands(self.preamp, &self.gains)?;
        if self.presets.len() > limits::EQ_PRESETS {
            return Err(format!("more than {} presets", limits::EQ_PRESETS));
        }
        for p in &self.presets {
            check_len("preset", &p.id, limits::ID_LEN)?;
            check_name(&p.name)?;
        }
        if let Some(p) = &self.preset {
            check_len("preset", p, limits::ID_LEN)?;
        }
        check_name(&self.output)?;
        check_name(&self.output_kind)
    }
}

/// A server for the TV, from the phone's profile. Carries no password: an OpenSubsonic API key
/// or a salted token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerHandover {
    #[serde(deserialize_with = "shown")]
    pub name: String,
    /// As the client reads it once it arrives ([`parsed_url`]).
    #[serde(deserialize_with = "parsed_url")]
    pub url: String,
    pub credential: Credential,
    /// Trust the server's own certificate: `pinned_certificate` (SHA-256, hex).
    pub allow_self_signed: bool,
    pub pinned_certificate: Option<String>,
}

impl ServerHandover {
    /// As a TV accepts it, which every handover passes through before it is sent
    /// ([`crate::phone::Connection::send`]): the name as it may be shown, cut to the limit (it
    /// is typed freely on the phone, and a longer one could not be handed over), and the
    /// address without a user name or password in it, which the client never used and the TV
    /// would show.
    pub fn limited(mut self) -> Self {
        self.name = infrasonic_text::line(&self.name, limits::NAME);
        self.url = self.url.trim().to_string();
        if let Ok(mut url) = url::Url::parse(&self.url)
            && (!url.username().is_empty() || url.password().is_some())
            && url.set_username("").is_ok()
            && url.set_password(None).is_ok()
        {
            self.url = url.into();
        }
        self
    }

    fn check(&self) -> Result<(), String> {
        check_name(&self.name)?;
        check_len("url", &self.url, limits::URL)?;
        // The TV shows the address before it uses it: what it shows has to be what it connects
        // to. So refused rather than cleaned: characters that cannot be seen (a direction
        // override turns the rest around), spaces at the ends the parser drops, and a user
        // name, behind which https://music.home@evil.example/ reaches evil.example.
        if self.url.chars().any(unseen_in_url) || self.url.trim() != self.url {
            return Err("the server's address carries characters that cannot be seen".into());
        }
        let url = url::Url::parse(&self.url)
            .map_err(|e| format!("the server's address is no URL: {e}"))?;
        if !matches!(url.scheme(), "https" | "http") || !url.has_host() {
            return Err("the server's address is no http(s) URL".into());
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("the server's address carries a user name".into());
        }
        if let Some(c) = &self.pinned_certificate {
            check_hex(c, 32)?;
        }
        match &self.credential {
            Credential::ApiKey { key } => check_len("key", &key.0, limits::FIELD),
            Credential::Token {
                username,
                token,
                salt,
            } => {
                check_len("username", username, limits::FIELD)?;
                check_len("token", &token.0, limits::FIELD)?;
                check_len("salt", salt, limits::FIELD)
            }
        }
    }
}

/// The phone's relay for the songs of its local library: its address, a token for the
/// library alone, and its certificate to pin (SHA-256, hex).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryHandover {
    pub url: String,
    pub key: Secret,
    pub certificate: String,
}

impl LibraryHandover {
    fn check(&self) -> Result<(), String> {
        check_len("url", &self.url, limits::URL)?;
        if !self.url.starts_with("https://") {
            return Err("the relay's address is no https URL".into());
        }
        check_len("key", &self.key.0, limits::FIELD)?;
        check_hex(&self.certificate, 32)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Credential {
    ApiKey {
        key: Secret,
    },
    /// `token` = md5(password + salt).
    Token {
        username: String,
        token: Secret,
        salt: String,
    },
}

/// A secret that stays out of logs.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<secret>")
    }
}

// --- From the TV to a paired phone ---

/// What the TV tells its phones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    Pong,
    /// An engine event, and the TV's state after it. `status` leaves out the queue, which only
    /// [`Message::State`] carries.
    Event {
        event: Event,
        status: Snapshot,
    },
    /// The whole state: after the queue changed, or when the phone may have missed something.
    State {
        state: State,
    },
    Visualizer {
        state: VisualizerState,
    },
    /// The TV's equalizer changed.
    Equalizer {
        state: EqualizerState,
    },
    /// A request of this phone failed.
    Problem {
        message: String,
    },
    /// A message of a newer app.
    #[serde(other)]
    Unknown,
}

impl Wire for Message {
    fn check(&self) -> Result<(), String> {
        match self {
            Self::Equalizer { state } => state.check(),
            Self::State { state } => state.check(),
            _ => Ok(()),
        }
    }
}

/// What the TV plays and from which server.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub snapshot: Snapshot,
    pub visualizer: VisualizerState,
    /// Name of the server the TV plays from, if it is connected to one.
    #[serde(default, deserialize_with = "shown_option")]
    pub server: Option<String>,
    /// The TV's equalizer, once its app reported it (an older app never does).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equalizer: Option<EqualizerState>,
}

impl State {
    pub(crate) fn check(&self) -> Result<(), String> {
        self.equalizer
            .as_ref()
            .map_or(Ok(()), EqualizerState::check)
    }
}

fn check_len(what: &str, s: &str, max: usize) -> Result<(), String> {
    if s.len() > max {
        return Err(format!("{what} longer than {max} bytes"));
    }
    Ok(())
}

/// A name: what it carries that may not be shown is gone already ([`shown`]).
fn check_name(s: &str) -> Result<(), String> {
    if s.chars().count() > limits::NAME {
        return Err(format!("a name longer than {} characters", limits::NAME));
    }
    Ok(())
}

/// A name from the other side as it may be shown ([`infrasonic_text::line`]): cleaned as it
/// arrives rather than refused, so that a device whose name carries a direction override stays
/// reachable, without it.
fn shown<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    Ok(infrasonic_text::line(&String::deserialize(d)?, usize::MAX))
}

fn shown_option<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.map(|s| infrasonic_text::line(&s, usize::MAX)))
}

/// A server's address as the client reads it, which is what the TV shows before it connects:
/// the parser drops or maps what the host cannot hold (blank fillers, variation selectors,
/// fullwidth letters, `%2E`), so a host shown as written could read as another one than it
/// reaches. One with characters that cannot be seen or spaces at its ends stays as written,
/// for [`ServerHandover::check`] to refuse rather than clean, as does one that does not parse.
/// An address the app's form wrote (trimmed, no slash at the end, lower case) stays as it is.
fn parsed_url<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    let url = String::deserialize(d)?;
    if url.chars().any(unseen_in_url) || url.trim() != url {
        return Ok(url);
    }
    let Ok(parsed) = url::Url::parse(&url) else {
        return Ok(url);
    };
    // Without the slash the parser adds to an empty path: the apps keep a server's address
    // without it (Servers.kt), and compare it so.
    let bare = parsed.path() == "/" && parsed.query().is_none() && parsed.fragment().is_none();
    let parsed = String::from(parsed);
    Ok(match parsed.strip_suffix('/') {
        Some(without) if bare => without.to_string(),
        _ => parsed,
    })
}

/// A character that hides itself or turns the text around it in an address as it is shown:
/// [`infrasonic_text::is_hidden`], white space other than a plain space (which a path may
/// hold and shows as it is), and the marks that only a name may keep (direction marks,
/// zero-width characters, the soft hyphen).
fn unseen_in_url(c: char) -> bool {
    infrasonic_text::is_hidden(c)
        || (c.is_whitespace() && c != ' ')
        || matches!(
            c,
            '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}'
        )
}

/// `s` is `bytes` bytes in lowercase hex.
fn check_hex(s: &str, bytes: usize) -> Result<(), String> {
    if s.len() != bytes * 2 || !s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(format!("not {bytes} bytes of hex"));
    }
    Ok(())
}

/// The preamp and one gain per band, each a number: JSON reads one beyond `f32` as infinity,
/// which it cannot write again.
fn check_bands(preamp: f32, gains: &[f32]) -> Result<(), String> {
    if gains.len() != limits::EQ_BANDS {
        return Err(format!("{} bands, not {}", gains.len(), limits::EQ_BANDS));
    }
    if !preamp.is_finite() || !gains.iter().all(|g| g.is_finite()) {
        return Err("a level that is no finite number".into());
    }
    Ok(())
}

fn check_ids(ids: &[String]) -> Result<(), String> {
    if ids.len() > limits::IDS {
        return Err(format!("{} songs, at most {}", ids.len(), limits::IDS));
    }
    if ids
        .iter()
        .any(|id| id.is_empty() || id.len() > limits::ID_LEN)
    {
        return Err(format!(
            "a song id that is empty or longer than {} bytes",
            limits::ID_LEN
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_server_name_is_cut_before_it_is_sent() {
        let server = ServerHandover {
            name: "\u{202e}Navidrome ".repeat(20),
            url: "https://music.example".into(),
            credential: Credential::ApiKey {
                key: Secret("k".into()),
            },
            allow_self_signed: false,
            pinned_certificate: None,
        };
        assert!(server.check().is_err());
        let server = server.limited();
        assert_eq!(server.name.chars().count(), limits::NAME);
        assert!(!server.name.contains('\u{202e}'));
        assert_eq!(server.check(), Ok(()));
        // An address with spaces at its ends, as a form may keep it, goes without them.
        let padded = ServerHandover {
            url: " https://music.example/rest ".into(),
            ..server
        };
        assert!(padded.check().is_err());
        let trimmed = padded.limited();
        assert_eq!(trimmed.url, "https://music.example/rest");
        assert_eq!(trimmed.check(), Ok(()));
    }

    #[test]
    fn an_address_that_hides_what_it_reaches_is_refused() {
        let server = |url: &str| ServerHandover {
            name: "Music".into(),
            url: url.into(),
            credential: Credential::ApiKey {
                key: Secret("k".into()),
            },
            allow_self_signed: false,
            pinned_certificate: None,
        };
        // Shown, the override turns it into https://music.home/library?id=/elpmaxe.live@
        for url in [
            "https://\u{202e}@evil.example/=di?yrarbil/emoh.cisum",
            "https://music.home\u{200f}/",
            "https://music.home/\u{a0}x",
            "https://music.home/\u{1b}[2J",
            "https://music\u{ad}.home/",
            "https://music.home@evil.example/",
            "https://music.home      @evil.example/",
            "https:///music.home@evil.example/",
            "https://anna:secret@music.home/",
            " https://music.home/",
            "https://music.home/ ",
            "ftp://music.home/",
        ] {
            let request = Request::UseServer {
                server: server(url),
            };
            let decoded = Request::decode(&serde_json::to_vec(&request).expect("json"));
            assert!(matches!(decoded, Err(Error::Protocol(_))), "{url:?}");
        }
        // What the parser makes of the host is what the TV shows.
        for (sent, shown) in [
            (
                "https://music.home\u{3164}\u{3164}\u{3164}.evil.example/",
                "https://music.home.evil.example",
            ),
            ("https://music\u{fe0f}.home/", "https://music.home"),
            ("https://music%2Ehome/", "https://music.home"),
            ("https://\u{ff4d}usic.home/", "https://music.home"),
            ("https://2130706433/", "https://127.0.0.1"),
            ("https:\\\\music.home\\rest", "https://music.home/rest"),
            ("https://music.example", "https://music.example"),
            ("https://music.example/?a#b", "https://music.example/?a#b"),
            ("https://music.example/?", "https://music.example/?"),
            (
                "https://music.home:4533/navidrome/",
                "https://music.home:4533/navidrome/",
            ),
            (
                "https://music.home:4533/navidrome",
                "https://music.home:4533/navidrome",
            ),
        ] {
            let request = Request::UseServer {
                server: server(sent),
            };
            let decoded = Request::decode(&serde_json::to_vec(&request).expect("json"));
            assert!(
                matches!(&decoded, Ok(Request::UseServer { server }) if server.url == shown),
                "{sent:?}: {decoded:?}"
            );
        }
        let braille = format!("https://music.home{}.evil.example/", "\u{2800}".repeat(40));
        let request = Request::UseServer {
            server: server(&braille),
        };
        match Request::decode(&serde_json::to_vec(&request).expect("json")) {
            Ok(Request::UseServer { server }) => assert!(server.url.is_ascii(), "{}", server.url),
            other => panic!("{other:?}"),
        }
        for url in [
            "https://music.home:4533/navidrome",
            "https://müsik.example/",
            "https://music.home/my music/",
            "HTTPS://music.home/",
        ] {
            assert_eq!(server(url).check(), Ok(()), "{url}");
        }
    }

    #[test]
    fn names_arrive_as_they_may_be_shown() {
        // A terminal's title, a name turned around, an isolate that never closes.
        let hostile = "Living\u{1b}]0;x\u{7} room\u{202e}VT\u{2067}";
        let shown = "Living]0;x roomVT";
        let json = |s: &str| serde_json::to_string(s).expect("json");
        let pair = format!(
            r#"{{"type":"pair","version":2,"name":{},"spake":"00"}}"#,
            json(hostile)
        );
        assert!(matches!(
            Hello::decode(pair.as_bytes()).expect("pair"),
            Hello::Pair { name, .. } if name == shown
        ));
        let welcome = Answer::Welcome {
            version: 2,
            tv: hostile.into(),
            state: State {
                server: Some(hostile.into()),
                equalizer: Some(EqualizerState {
                    output: hostile.into(),
                    output_kind: hostile.into(),
                    presets: vec![EqualizerPreset {
                        id: "p".into(),
                        name: hostile.into(),
                        built_in: false,
                    }],
                    ..EqualizerState::default().limited()
                }),
                ..State::default()
            },
        };
        let json_welcome = serde_json::to_vec(&welcome).expect("json");
        let Answer::Welcome { tv, state, .. } = Answer::decode(&json_welcome).expect("welcome")
        else {
            panic!("not a welcome")
        };
        let eq = state.equalizer.expect("equalizer");
        for name in [
            &tv,
            &state.server.expect("server"),
            &eq.output,
            &eq.output_kind,
            &eq.presets[0].name,
        ] {
            assert_eq!(name, shown);
        }
        let paired = Answer::Paired {
            mac: "0".repeat(64),
            phone: "0".repeat(32),
            token: Secret("0".repeat(64)),
            tv: hostile.into(),
        };
        let json_paired = serde_json::to_vec(&paired).expect("json");
        assert!(matches!(
            Answer::decode(&json_paired).expect("paired"),
            Answer::Paired { tv, .. } if tv == shown
        ));
        let save = Request::Equalizer {
            command: EqualizerCommand::Save {
                name: hostile.into(),
            },
        };
        let decoded = Request::decode(&serde_json::to_vec(&save).expect("json"));
        assert!(
            matches!(&decoded, Ok(Request::Equalizer { command: EqualizerCommand::Save { name } }) if name == shown),
            "{decoded:?}"
        );
        let use_server = Request::UseServer {
            server: ServerHandover {
                name: hostile.into(),
                url: "https://music.example".into(),
                credential: Credential::ApiKey {
                    key: Secret("k".into()),
                },
                allow_self_signed: false,
                pinned_certificate: None,
            },
        };
        let decoded = Request::decode(&serde_json::to_vec(&use_server).expect("json"));
        assert!(
            matches!(&decoded, Ok(Request::UseServer { server }) if server.name == shown),
            "{decoded:?}"
        );
        // A state without a server still reads.
        let mut state = serde_json::to_value(Message::State {
            state: State::default(),
        })
        .expect("json");
        state["state"]
            .as_object_mut()
            .expect("state")
            .remove("server");
        let state = Message::decode(&serde_json::to_vec(&state).expect("json"));
        assert!(matches!(state, Ok(Message::State { state }) if state.server.is_none()));
    }

    #[test]
    fn a_frame_is_its_length_and_json() {
        let frame = Request::Ping.encode().expect("encode");
        assert_eq!(&frame[..4], &15u32.to_be_bytes());
        assert_eq!(&frame[4..], br#"{"type":"ping"}"#);
    }

    #[test]
    fn requests_of_newer_apps_are_unsupported_not_errors() {
        let r = Request::decode(br#"{"type":"dance","style":"tango"}"#).expect("decode");
        assert_eq!(r, Request::Unsupported);
        let m = Message::decode(br#"{"type":"confetti"}"#).expect("decode");
        assert_eq!(m, Message::Unknown);
    }

    #[test]
    fn too_many_or_too_long_ids_are_refused() {
        let many = Request::Enqueue {
            ids: vec!["a".into(); limits::IDS + 1],
        };
        let json = serde_json::to_vec(&many).expect("json");
        assert!(matches!(Request::decode(&json), Err(Error::Protocol(_))));
        let long = Request::Play {
            ids: vec!["x".repeat(limits::ID_LEN + 1)],
            start: 0,
        };
        let json = serde_json::to_vec(&long).expect("json");
        assert!(matches!(Request::decode(&json), Err(Error::Protocol(_))));
    }

    #[test]
    fn a_server_needs_an_http_url_and_has_no_password_field() {
        let json = br#"{"type":"use_server","server":{"name":"home","url":"file:///etc/passwd",
            "credential":{"kind":"api_key","key":"k"},"allow_self_signed":false,"pinned_certificate":null}}"#;
        assert!(Request::decode(json).is_err());
        let json = br#"{"type":"use_server","server":{"name":"home","url":"https://music.example",
            "credential":{"kind":"plain","username":"u","password":"p"},"allow_self_signed":false,"pinned_certificate":null}}"#;
        assert!(Request::decode(json).is_err());
    }

    #[test]
    fn an_older_tv_reports_no_equalizer_and_a_newer_one_only_valid_ones() {
        // What an older TV sends: no equalizer.
        let state = serde_json::to_string(&Message::State {
            state: State::default(),
        })
        .expect("json");
        assert!(!state.contains("equalizer"), "{state}");
        match Message::decode(state.as_bytes()) {
            Ok(Message::State { state }) => assert_eq!(state.equalizer, None),
            other => panic!("{other:?}"),
        }
        let bad = Message::Equalizer {
            state: EqualizerState {
                gains: vec![0.0; 3],
                ..EqualizerState::default()
            },
        };
        let json = serde_json::to_vec(&bad).expect("json");
        assert!(matches!(Message::decode(&json), Err(Error::Protocol(_))));
        let fixed = Message::Equalizer {
            state: EqualizerState::default().limited(),
        };
        let json = serde_json::to_vec(&fixed).expect("json");
        assert_eq!(Message::decode(&json).expect("decode"), fixed);
    }

    #[test]
    fn levels_beyond_f32_are_refused() {
        let gains = ["0"; limits::EQ_BANDS].join(",");
        for (preamp, first) in [("1e39", "0"), ("0", "-1e39")] {
            let gains = gains.replacen('0', first, 1);
            let request = format!(
                r#"{{"type":"equalizer","command":{{"type":"levels","preamp":{preamp},"gains":[{gains}]}}}}"#
            );
            assert!(Request::decode(request.as_bytes()).is_err(), "{request}");
        }
        let fine = format!(
            r#"{{"type":"equalizer","command":{{"type":"levels","preamp":-3.5,"gains":[{gains}]}}}}"#
        );
        let read = Request::decode(fine.as_bytes()).expect("read");
        assert_eq!(
            Request::decode(&read.encode().expect("write")[4..]).expect("again"),
            read
        );
    }

    #[test]
    fn secrets_stay_out_of_debug_output() {
        let h = Hello::Hello {
            version: 1,
            newest: None,
            phone: "00".repeat(16),
            token: Secret("cafe".repeat(16)),
        };
        assert!(!format!("{h:?}").contains("cafe"));
    }

    #[tokio::test]
    async fn a_frame_larger_than_the_limit_is_not_read() {
        let mut data: &[u8] = &[0, 1, 0, 0, b'{'];
        assert!(matches!(
            read(&mut data, 1024).await,
            Err(Error::Protocol(_))
        ));
        let mut cut: &[u8] = &[0, 0, 0, 9, b'{'];
        assert!(matches!(read(&mut cut, 1024).await, Err(Error::Closed)));
    }
}

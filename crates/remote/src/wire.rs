// SPDX-License-Identifier: GPL-3.0-only
//! The messages between phone and TV, and how they travel: a frame is a 4-byte big-endian
//! length and that many bytes of JSON.
//!
//! Before the TV knows the phone, the phone sends a [`Hello`] and the TV answers with an
//! [`Answer`]. Afterwards the phone sends [`Request`]s and the TV [`Message`]s. Kinds a side
//! does not know yet arrive as `Unsupported` / `Unknown` instead of breaking the connection,
//! so that a newer phone can talk to an older TV.

use infrasonic_engine::{Event, RepeatMode, Snapshot};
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
    /// A paired phone: the id and token it got when pairing.
    Hello {
        version: u32,
        phone: String,
        token: Secret,
    },
    /// A phone that wants to pair: its name and the first SPAKE2 message (hex).
    Pair {
        version: u32,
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
    /// The phone is in; what the TV plays now.
    Welcome {
        version: u32,
        /// The TV's name.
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
        tv: String,
    },
    Refused {
        reason: Refusal,
    },
}

impl Wire for Answer {
    fn check(&self) -> Result<(), String> {
        match self {
            Self::Welcome { tv, .. } => check_name(tv),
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
    /// The phone and the TV speak different versions of the protocol: update both apps.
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
            Self::Version => "the apps on the phone and the TV need the same version",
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

impl From<Command> for infrasonic_engine::Command {
    fn from(c: Command) -> Self {
        use infrasonic_engine::Command as E;
        match c {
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
            Command::SetRepeat { repeat } => E::SetRepeat(repeat),
            Command::SetVolume { volume } => E::SetVolume(volume.min(100)),
        }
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

/// A server for the TV, from the phone's profile. Carries no password: an OpenSubsonic API key
/// or a salted token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerHandover {
    pub name: String,
    pub url: String,
    pub credential: Credential,
    /// Trust the server's own certificate: `pinned_certificate` (SHA-256, hex).
    pub allow_self_signed: bool,
    pub pinned_certificate: Option<String>,
}

impl ServerHandover {
    fn check(&self) -> Result<(), String> {
        check_name(&self.name)?;
        check_len("url", &self.url, limits::URL)?;
        if !(self.url.starts_with("https://") || self.url.starts_with("http://")) {
            return Err("the server's address is no http(s) URL".into());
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
    /// A request of this phone failed.
    Problem {
        message: String,
    },
    /// A message of a newer app.
    #[serde(other)]
    Unknown,
}

impl Wire for Message {}

/// What the TV plays and from which server.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub snapshot: Snapshot,
    pub visualizer: VisualizerState,
    /// Name of the server the TV plays from, if it is connected to one.
    pub server: Option<String>,
}

fn check_len(what: &str, s: &str, max: usize) -> Result<(), String> {
    if s.len() > max {
        return Err(format!("{what} longer than {max} bytes"));
    }
    Ok(())
}

fn check_name(s: &str) -> Result<(), String> {
    if s.chars().count() > limits::NAME || s.chars().any(char::is_control) {
        return Err(format!(
            "a name longer than {} characters or with control characters",
            limits::NAME
        ));
    }
    Ok(())
}

/// `s` is `bytes` bytes in lowercase hex.
fn check_hex(s: &str, bytes: usize) -> Result<(), String> {
    if s.len() != bytes * 2 || !s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(format!("not {bytes} bytes of hex"));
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
    fn secrets_stay_out_of_debug_output() {
        let h = Hello::Hello {
            version: 1,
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

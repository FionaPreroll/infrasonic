// SPDX-License-Identifier: GPL-3.0-only
//! Records and enums that cross the language boundary, and their conversions.

use infrasonic_core::CoreError;
use infrasonic_core::offline;
use infrasonic_engine as engine;
use infrasonic_subsonic as ss;
use serde::{Deserialize, Serialize};

/// Errors reported to Kotlin.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    /// Wrong username, password or API key.
    #[error("{reason}")]
    Auth { reason: String },
    /// The server refused the request (Subsonic error code).
    #[error("{reason}")]
    Server { code: i32, reason: String },
    /// No connection, TLS failure, timeout or an HTTP error status.
    #[error("{reason}")]
    Network { reason: String },
    /// The server answered with something that is not a Subsonic response.
    #[error("{reason}")]
    Protocol { reason: String },
    /// The server does not offer this feature.
    #[error("{reason}")]
    NotSupported { reason: String },
    /// A call that needs a server while none is connected.
    #[error("not connected to a server")]
    NotConnected,
    #[error("{reason}")]
    Other { reason: String },
}

impl From<ss::Error> for FfiError {
    fn from(e: ss::Error) -> Self {
        let reason = error_chain(&e);
        if e.is_auth_error() {
            return FfiError::Auth { reason };
        }
        if e.is_not_supported() {
            return FfiError::NotSupported { reason };
        }
        match e {
            ss::Error::Api { code, .. } => FfiError::Server { code, reason },
            ss::Error::Http(_) => FfiError::Network { reason },
            ss::Error::Url(_) | ss::Error::Tls(_) => FfiError::Other { reason },
            ss::Error::Decode { .. }
            | ss::Error::MissingPayload { .. }
            | ss::Error::TooLarge { .. } => FfiError::Protocol { reason },
        }
    }
}

impl From<CoreError> for FfiError {
    fn from(e: CoreError) -> Self {
        match e {
            CoreError::Subsonic(e) => e.into(),
            CoreError::Config(e) => FfiError::Other {
                reason: e.to_string(),
            },
        }
    }
}

/// The message of an error and of its causes, so that e.g. TLS problems are visible.
fn error_chain(e: &dyn std::error::Error) -> String {
    let mut s = e.to_string();
    let mut cur = e.source();
    while let Some(c) = cur {
        let m = c.to_string();
        if !s.contains(&m) {
            s.push_str(": ");
            s.push_str(&m);
        }
        cur = c.source();
    }
    s
}

pub type Result<T, E = FfiError> = std::result::Result<T, E>;

/// How to log in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServerAuth {
    /// Salted token (`t`/`s`); the password itself is not stored. See [`token_auth`].
    Token {
        username: String,
        token: String,
        salt: String,
    },
    /// Legacy login with the password in every request, for servers that cannot check tokens
    /// (e.g. LDAP setups).
    Plain { username: String, password: String },
    /// OpenSubsonic API key.
    ApiKey { key: String },
}

impl ServerAuth {
    pub(crate) fn to_auth(&self) -> ss::Auth {
        match self.clone() {
            ServerAuth::Token {
                username,
                token,
                salt,
            } => ss::Auth::SaltedToken {
                username,
                token,
                salt,
            },
            ServerAuth::Plain { username, password } => ss::Auth::Plain { username, password },
            ServerAuth::ApiKey { key } => ss::Auth::ApiKey { key },
        }
    }

    pub(crate) fn username(&self) -> &str {
        match self {
            ServerAuth::Token { username, .. } | ServerAuth::Plain { username, .. } => username,
            ServerAuth::ApiKey { .. } => "",
        }
    }
}

/// Token login data for a password: `md5(password + salt)` with a fresh salt.
#[uniffi::export]
pub fn token_auth(username: String, password: String) -> ServerAuth {
    match ss::Auth::salted(&username, &password) {
        ss::Auth::SaltedToken {
            username,
            token,
            salt,
        } => ServerAuth::Token {
            username,
            token,
            salt,
        },
        _ => unreachable!("Auth::salted returns a salted token"),
    }
}

/// A configured server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ServerProfile {
    /// Stable id chosen by the app.
    pub id: String,
    pub name: String,
    pub url: String,
    pub auth: ServerAuth,
    /// Trust the server's own certificate (self-signed, a home CA) instead of a CA's: the one
    /// in `pinned_certificate`, or on first use the one the server presents.
    pub allow_self_signed: bool,
    /// SHA-256 (hex) of the trusted certificate when `allow_self_signed` is set; filled in
    /// from [`ServerStatus::certificate`] after the first connection.
    #[serde(default)]
    #[uniffi(default = None)]
    pub pinned_certificate: Option<String>,
}

impl ServerProfile {
    pub(crate) fn client(&self) -> Result<ss::Client> {
        let b =
            ss::Client::builder(&self.url, self.auth.to_auth()).client_name("infrasonic-android");
        let b = if self.allow_self_signed {
            b.trust_own_certificate(self.pinned_certificate.as_deref())
        } else {
            b
        };
        Ok(b.build()?)
    }

    /// Directory name for this server's cache and pinned songs.
    pub(crate) fn key(&self) -> String {
        infrasonic_core::cache::server_key(&self.url, self.auth.username())
    }
}

/// What the server said about itself.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ServerStatus {
    /// Subsonic API version.
    pub version: String,
    /// `navidrome`, `gonic`, ... (OpenSubsonic servers only).
    pub server_type: Option<String>,
    pub server_version: Option<String>,
    pub open_subsonic: bool,
    /// Whether the session talks to the server (false in offline mode).
    pub online: bool,
    /// SHA-256 (hex) of the certificate the server presented, for a profile that trusts the
    /// server's own certificate; to be kept as `ServerProfile::pinned_certificate`.
    pub certificate: Option<String>,
}

impl ServerStatus {
    pub(crate) fn from_info(i: &ss::ServerInfo, client: &ss::Client) -> Self {
        Self {
            version: i.version.clone(),
            server_type: i.server_type.clone(),
            server_version: i.server_version.clone(),
            open_subsonic: i.open_subsonic,
            online: !i.version.is_empty(),
            certificate: client.certificate(),
        }
    }
}

/// A song (or podcast episode).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: Option<String>,
    pub artist_id: Option<String>,
    pub parent: Option<String>,
    /// Seconds.
    pub duration: Option<u32>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub cover_art: Option<String>,
    pub suffix: Option<String>,
    pub content_type: Option<String>,
    pub transcoded_suffix: Option<String>,
    pub transcoded_content_type: Option<String>,
    /// Kbit/s.
    pub bit_rate: Option<u32>,
    /// Bytes.
    pub size: Option<u64>,
    pub starred: bool,
    /// 1–5, `None` when unrated.
    pub rating: Option<u8>,
    pub play_count: Option<u64>,
    /// `music`, `podcast`, ...
    pub media_type: Option<String>,
    pub track_gain: Option<f32>,
    pub album_gain: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_peak: Option<f32>,
}

impl From<&ss::Child> for Song {
    fn from(c: &ss::Child) -> Self {
        let rg = c.replay_gain.unwrap_or_default();
        Self {
            id: c.id.clone(),
            title: c.title.clone(),
            artist: c.artist_name().to_string(),
            album: c.album.clone().unwrap_or_default(),
            album_id: c.album_id.clone(),
            artist_id: c.artist_id.clone(),
            parent: c.parent.clone(),
            duration: c.duration,
            track: c.track,
            disc: c.disc_number,
            year: c.year,
            genre: c.genre.clone(),
            cover_art: c.cover_art.clone(),
            suffix: c.suffix.clone(),
            content_type: c.content_type.clone(),
            transcoded_suffix: c.transcoded_suffix.clone(),
            transcoded_content_type: c.transcoded_content_type.clone(),
            bit_rate: c.bit_rate,
            size: c.size,
            starred: c.is_starred(),
            rating: c.user_rating.filter(|r| *r > 0),
            play_count: c.play_count,
            media_type: c.media_type.clone(),
            track_gain: rg.track_gain.or(rg.fallback_gain),
            album_gain: rg.album_gain.or(rg.fallback_gain),
            track_peak: rg.track_peak,
            album_peak: rg.album_peak,
        }
    }
}

impl From<&Song> for ss::Child {
    fn from(s: &Song) -> Self {
        let rg = ss::ReplayGain {
            track_gain: s.track_gain,
            album_gain: s.album_gain,
            track_peak: s.track_peak,
            album_peak: s.album_peak,
            ..ss::ReplayGain::default()
        };
        let has_rg = rg.track_gain.is_some() || rg.album_gain.is_some();
        ss::Child {
            id: s.id.clone(),
            parent: s.parent.clone(),
            is_dir: false,
            title: s.title.clone(),
            album: (!s.album.is_empty()).then(|| s.album.clone()),
            artist: (!s.artist.is_empty()).then(|| s.artist.clone()),
            track: s.track,
            year: s.year,
            genre: s.genre.clone(),
            cover_art: s.cover_art.clone(),
            size: s.size,
            content_type: s.content_type.clone(),
            suffix: s.suffix.clone(),
            transcoded_content_type: s.transcoded_content_type.clone(),
            transcoded_suffix: s.transcoded_suffix.clone(),
            duration: s.duration,
            bit_rate: s.bit_rate,
            play_count: s.play_count,
            disc_number: s.disc,
            starred: s.starred.then(|| "1".to_string()),
            album_id: s.album_id.clone(),
            artist_id: s.artist_id.clone(),
            media_type: s.media_type.clone(),
            user_rating: s.rating,
            replay_gain: has_rg.then_some(rg),
            ..ss::Child::default()
        }
    }
}

impl From<&engine::Track> for Song {
    fn from(t: &engine::Track) -> Self {
        let rg = t.replay_gain.unwrap_or_default();
        Self {
            id: t.id.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            album_id: t.album_id.clone(),
            artist_id: t.artist_id.clone(),
            parent: None,
            duration: t.duration.map(|d| d.round() as u32),
            track: t.track_number,
            disc: t.disc_number,
            year: t.year,
            genre: t.genre.clone(),
            cover_art: t.cover_art.clone(),
            suffix: t.suffix.clone(),
            content_type: t.content_type.clone(),
            transcoded_suffix: None,
            transcoded_content_type: None,
            bit_rate: t.bit_rate,
            size: None,
            starred: t.starred,
            rating: t.rating,
            play_count: None,
            media_type: None,
            track_gain: rg.track_gain,
            album_gain: rg.album_gain,
            track_peak: rg.track_peak,
            album_peak: rg.album_peak,
        }
    }
}

pub(crate) fn songs(children: &[ss::Child]) -> Vec<Song> {
    children
        .iter()
        .filter(|c| !c.is_dir)
        .map(Song::from)
        .collect()
}

pub(crate) fn children(songs: &[Song]) -> Vec<ss::Child> {
    songs.iter().map(ss::Child::from).collect()
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub artist: Option<String>,
    pub artist_id: Option<String>,
    pub cover_art: Option<String>,
    pub song_count: Option<u32>,
    pub duration: Option<u32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub starred: bool,
    pub rating: Option<u8>,
    pub play_count: Option<u64>,
    pub created: Option<String>,
    /// Filled by `album`, empty in lists.
    pub songs: Vec<Song>,
}

impl From<&ss::Album> for Album {
    fn from(a: &ss::Album) -> Self {
        Self {
            id: a.id.clone(),
            name: a.display_name().to_string(),
            artist: a.artist.clone(),
            artist_id: a.artist_id.clone(),
            cover_art: a.cover_art.clone(),
            song_count: a.song_count,
            duration: a.duration,
            year: a.year,
            genre: a.genre.clone(),
            starred: a.starred.is_some(),
            rating: a.user_rating.filter(|r| *r > 0),
            play_count: a.play_count,
            created: a.created.clone(),
            songs: songs(&a.song),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub cover_art: Option<String>,
    pub album_count: Option<u32>,
    pub starred: bool,
    /// Filled by `artist`, empty in lists.
    pub albums: Vec<Album>,
}

impl From<&ss::Artist> for Artist {
    fn from(a: &ss::Artist) -> Self {
        Self {
            id: a.id.clone(),
            name: a.name.clone(),
            cover_art: a.cover_art.clone(),
            album_count: a.album_count,
            starred: a.starred.is_some(),
            albums: a.album.iter().map(Album::from).collect(),
        }
    }
}

/// Artists under one index letter.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ArtistGroup {
    pub name: String,
    pub artists: Vec<Artist>,
}

impl From<&ss::ArtistIndex> for ArtistGroup {
    fn from(i: &ss::ArtistIndex) -> Self {
        Self {
            name: i.name.clone(),
            artists: i.artist.iter().map(Artist::from).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ArtistInfo {
    pub biography: Option<String>,
    pub image_url: Option<String>,
    pub last_fm_url: Option<String>,
    pub similar: Vec<Artist>,
}

/// A folder in file view.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    pub folders: Vec<FolderEntry>,
    pub songs: Vec<Song>,
}

impl From<&ss::Directory> for Folder {
    fn from(d: &ss::Directory) -> Self {
        Self {
            id: d.id.clone(),
            name: d.name.clone(),
            parent: d.parent.clone(),
            folders: d
                .child
                .iter()
                .filter(|c| c.is_dir)
                .map(|c| FolderEntry {
                    id: c.id.clone(),
                    name: c.title.clone(),
                    cover_art: c.cover_art.clone(),
                })
                .collect(),
            songs: songs(&d.child),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FolderEntry {
    pub id: String,
    pub name: String,
    pub cover_art: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub comment: Option<String>,
    pub owner: Option<String>,
    pub public: bool,
    pub song_count: Option<u32>,
    pub duration: Option<u32>,
    pub cover_art: Option<String>,
    pub changed: Option<String>,
    /// Filled by `playlist`, empty in lists.
    pub songs: Vec<Song>,
}

impl From<&ss::Playlist> for Playlist {
    fn from(p: &ss::Playlist) -> Self {
        Self {
            id: p.id.clone(),
            name: p.name.clone(),
            comment: p.comment.clone(),
            owner: p.owner.clone(),
            public: p.public,
            song_count: p.song_count,
            duration: p.duration,
            cover_art: p.cover_art.clone(),
            changed: p.changed.clone(),
            songs: songs(&p.entry),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SearchResult {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub songs: Vec<Song>,
}

impl From<&ss::SearchResult3> for SearchResult {
    fn from(r: &ss::SearchResult3) -> Self {
        Self {
            artists: r.artist.iter().map(Artist::from).collect(),
            albums: r.album.iter().map(Album::from).collect(),
            songs: songs(&r.song),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Genre {
    pub name: String,
    pub song_count: Option<u32>,
    pub album_count: Option<u32>,
}

/// Album lists (`getAlbumList2`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AlbumListKind {
    Random,
    Newest,
    Highest,
    Frequent,
    Recent,
    ByName,
    ByArtist,
    Starred,
    ByYear { from: i32, to: i32 },
    ByGenre { genre: String },
}

/// One line of lyrics; `start_ms` is set for synchronised lyrics.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LyricsLine {
    pub start_ms: Option<i64>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Lyrics {
    pub synced: bool,
    pub lang: Option<String>,
    pub lines: Vec<LyricsLine>,
}

impl From<infrasonic_core::lyrics::Lyrics> for Lyrics {
    fn from(l: infrasonic_core::lyrics::Lyrics) -> Self {
        Self {
            synced: l.synced,
            lang: l.lang,
            lines: l
                .lines
                .into_iter()
                .map(|x| LyricsLine {
                    start_ms: x.start_ms,
                    text: x.text,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Bookmark {
    pub song: Song,
    pub position_ms: u64,
    pub comment: Option<String>,
    pub changed: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Share {
    pub id: String,
    pub url: String,
    pub description: Option<String>,
    pub expires: Option<String>,
    pub visit_count: u64,
    pub songs: Vec<Song>,
}

impl From<&ss::Share> for Share {
    fn from(s: &ss::Share) -> Self {
        Self {
            id: s.id.clone(),
            url: s.url.clone(),
            description: s.description.clone(),
            expires: s.expires.clone(),
            visit_count: s.visit_count,
            songs: songs(&s.entry),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RadioStation {
    pub id: String,
    pub name: String,
    pub stream_url: String,
    pub home_page_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PodcastEpisode {
    pub id: String,
    pub channel_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub publish_date: Option<String>,
    /// `new`, `downloading`, `completed`, `error`, `deleted`, `skipped`.
    pub status: String,
    pub duration: Option<u32>,
    pub cover_art: Option<String>,
    /// Playable once the server has downloaded the episode.
    pub song: Option<Song>,
}

impl From<&ss::PodcastEpisode> for PodcastEpisode {
    fn from(e: &ss::PodcastEpisode) -> Self {
        Self {
            id: e.id.clone(),
            channel_id: e.channel_id.clone(),
            title: e.title.clone(),
            description: e.description.clone(),
            publish_date: e.publish_date.clone(),
            status: e.status.clone().unwrap_or_default(),
            duration: e.duration,
            cover_art: e.cover_art.clone(),
            song: e.as_song().as_ref().map(Song::from),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PodcastChannel {
    pub id: String,
    pub url: String,
    pub title: String,
    pub description: Option<String>,
    pub cover_art: Option<String>,
    pub image_url: Option<String>,
    pub status: String,
    pub error: Option<String>,
    pub episodes: Vec<PodcastEpisode>,
}

impl From<&ss::PodcastChannel> for PodcastChannel {
    fn from(c: &ss::PodcastChannel) -> Self {
        Self {
            id: c.id.clone(),
            url: c.url.clone(),
            title: c.title.clone().unwrap_or_else(|| c.url.clone()),
            description: c.description.clone(),
            cover_art: c.cover_art.clone(),
            image_url: c.original_image_url.clone(),
            status: c.status.clone().unwrap_or_default(),
            error: c.error_message.clone(),
            episodes: c.episode.iter().map(PodcastEpisode::from).collect(),
        }
    }
}

/// Server-side playback (`jukeboxControl`).
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum JukeboxCommand {
    Get,
    Set {
        ids: Vec<String>,
    },
    Add {
        ids: Vec<String>,
    },
    Start,
    Stop,
    Skip {
        index: u32,
        offset_secs: u32,
    },
    Clear,
    Remove {
        index: u32,
    },
    Shuffle,
    /// 0.0–1.0.
    SetGain {
        gain: f32,
    },
}

impl From<JukeboxCommand> for ss::JukeboxAction {
    fn from(c: JukeboxCommand) -> Self {
        match c {
            JukeboxCommand::Get => Self::Get,
            JukeboxCommand::Set { ids } => Self::Set(ids),
            JukeboxCommand::Add { ids } => Self::Add(ids),
            JukeboxCommand::Start => Self::Start,
            JukeboxCommand::Stop => Self::Stop,
            JukeboxCommand::Skip { index, offset_secs } => Self::Skip {
                index,
                offset: offset_secs,
            },
            JukeboxCommand::Clear => Self::Clear,
            JukeboxCommand::Remove { index } => Self::Remove(index),
            JukeboxCommand::Shuffle => Self::Shuffle,
            JukeboxCommand::SetGain { gain } => Self::SetGain(gain),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct JukeboxState {
    pub playing: bool,
    pub current_index: Option<u32>,
    pub position_secs: u32,
    pub gain: f32,
    /// Filled by [`JukeboxCommand::Get`].
    pub songs: Vec<Song>,
}

impl From<&ss::JukeboxStatus> for JukeboxState {
    fn from(s: &ss::JukeboxStatus) -> Self {
        Self {
            playing: s.playing,
            current_index: s.current_index.and_then(|i| u32::try_from(i).ok()),
            position_secs: s.position.unwrap_or(0),
            gain: s.gain.unwrap_or(1.0),
            songs: songs(&s.entry),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PlayState {
    Stopped,
    Buffering,
    Playing,
    Paused,
}

impl From<engine::PlayState> for PlayState {
    fn from(s: engine::PlayState) -> Self {
        match s {
            engine::PlayState::Stopped => Self::Stopped,
            engine::PlayState::Buffering => Self::Buffering,
            engine::PlayState::Playing => Self::Playing,
            engine::PlayState::Paused => Self::Paused,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Repeat {
    Off,
    All,
    One,
}

impl From<engine::RepeatMode> for Repeat {
    fn from(r: engine::RepeatMode) -> Self {
        match r {
            engine::RepeatMode::Off => Self::Off,
            engine::RepeatMode::All => Self::All,
            engine::RepeatMode::One => Self::One,
        }
    }
}

impl From<Repeat> for engine::RepeatMode {
    fn from(r: Repeat) -> Self {
        match r {
            Repeat::Off => Self::Off,
            Repeat::All => Self::All,
            Repeat::One => Self::One,
        }
    }
}

/// A queue entry; `uid` stays the same while the entry is in the queue.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct QueueItem {
    pub uid: u64,
    pub song: Song,
}

impl From<&engine::QueueEntry> for QueueItem {
    fn from(e: &engine::QueueEntry) -> Self {
        Self {
            uid: e.uid,
            song: Song::from(&e.track),
        }
    }
}

/// Playback state at one moment.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlayerState {
    pub state: PlayState,
    pub current: Option<QueueItem>,
    pub index: Option<u32>,
    /// Seconds.
    pub position: f64,
    pub duration: Option<f64>,
    pub volume: u8,
    pub repeat: Repeat,
    pub queue_length: u32,
    pub replay_gain_db: Option<f32>,
    pub underruns: u64,
}

impl From<&engine::Snapshot> for PlayerState {
    fn from(s: &engine::Snapshot) -> Self {
        Self {
            state: s.state.into(),
            current: s.current.as_ref().map(QueueItem::from),
            index: s.current_index.map(|i| i as u32),
            position: s.position,
            duration: s.duration,
            volume: s.volume,
            repeat: s.repeat.into(),
            queue_length: s.queue.len() as u32,
            replay_gain_db: s.replay_gain_db,
            underruns: s.underruns,
        }
    }
}

/// Notifications for the app; delivered on a background thread.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum PlayerEvent {
    StateChanged {
        state: PlayState,
    },
    /// `None` when playback stopped.
    TrackChanged {
        item: Option<QueueItem>,
    },
    QueueChanged,
    /// About twice per second while playing, and after seeks.
    Position {
        position: f64,
        duration: Option<f64>,
    },
    VolumeChanged {
        volume: u8,
    },
    RepeatChanged {
        repeat: Repeat,
    },
    QueueEnded,
    /// A play was submitted to the server.
    Scrobbled {
        id: String,
    },
    /// A song was downloaded for offline use.
    Pinned {
        id: String,
    },
    /// The download queue changed (see [`crate::Infrasonic::download_queue`]).
    DownloadsChanged,
    /// A problem that did not stop the session, e.g. a song that could not be played.
    Error {
        message: String,
    },
}

impl PlayerEvent {
    /// The event for the app, if it is one the app hears about.
    pub(crate) fn from_session(e: infrasonic_core::SessionEvent) -> Option<Self> {
        use infrasonic_core::SessionEvent as S;
        Some(match e {
            S::Engine(ev) => match ev {
                engine::Event::StateChanged(s) => Self::StateChanged { state: s.into() },
                engine::Event::TrackChanged(e) => Self::TrackChanged {
                    item: e.as_ref().map(QueueItem::from),
                },
                engine::Event::QueueChanged => Self::QueueChanged,
                engine::Event::Position { position, duration } => {
                    Self::Position { position, duration }
                }
                engine::Event::VolumeChanged(v) => Self::VolumeChanged { volume: v },
                engine::Event::RepeatChanged(r) => Self::RepeatChanged { repeat: r.into() },
                engine::Event::QueueEnded => Self::QueueEnded,
                engine::Event::Error(message) => Self::Error { message },
                // Kept by the library itself.
                engine::Event::ResumePoint { .. } => return None,
                // The app shows the `Error` that comes before it.
                engine::Event::Unplayable { .. } => return None,
            },
            S::Scrobbled { id } => Self::Scrobbled { id },
            S::Pinned { id } => Self::Pinned { id },
            S::Error(message) => Self::Error { message },
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct CacheUsage {
    pub cached_files: u64,
    pub cached_bytes: u64,
    pub pinned_files: u64,
    pub pinned_bytes: u64,
}

/// What to star or rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ItemKind {
    Song,
    Album,
    Artist,
}

/// A queue saved on the device, to resume playback (e.g. from a Bluetooth headset).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SavedQueue {
    pub songs: Vec<Song>,
    pub index: u32,
    /// Seconds.
    pub position: f64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct StoredQueue {
    pub songs: Vec<ss::Child>,
    pub index: u32,
    pub position: f64,
}

/// `profiles.json`: the configured servers and the one in use.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct StoredProfiles {
    pub active: Option<String>,
    pub list: Vec<ServerProfile>,
}

/// Equalizer settings: a preamp and one gain per band of [`equalizer_bands`], in dB.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct EqualizerSettings {
    pub preamp_db: f32,
    /// Missing bands count as 0 dB, extra ones are ignored.
    pub gains_db: Vec<f32>,
}

impl EqualizerSettings {
    pub(crate) fn to_engine(&self) -> infrasonic_engine::Equalizer {
        infrasonic_engine::Equalizer::new(self.preamp_db, &self.gains_db)
    }
}

/// The gain in dB that the bands `gains_db` give at each of `freqs` (in Hz), without the
/// preamp: the equalizer's curve.
#[uniffi::export]
pub fn equalizer_response(gains_db: Vec<f32>, freqs: Vec<f64>) -> Vec<f64> {
    infrasonic_engine::Equalizer::new(0.0, &gains_db).response_db(&freqs)
}

/// Center frequencies of the equalizer bands in Hz.
#[uniffi::export]
pub fn equalizer_bands() -> Vec<f32> {
    infrasonic_engine::eq::BANDS.to_vec()
}

/// The largest boost or cut of a band (and of the preamp) in dB.
#[uniffi::export]
pub fn equalizer_max_gain_db() -> f32 {
    infrasonic_engine::eq::MAX_GAIN_DB
}

/// The gain applied before the filters in dB: the preamp, lowered by the largest boost so
/// that boosted bands cannot clip.
#[uniffi::export]
pub fn equalizer_headroom_db(settings: EqualizerSettings) -> f32 {
    settings.to_engine().headroom_db()
}

/// How quickly the spectrum behind the equalizer curve follows the music.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SpectrumSpeed {
    Fast,
    Medium,
    Slow,
}

impl SpectrumSpeed {
    /// Time constant of the levels' fall, in seconds (they rise four times as fast).
    pub(crate) fn seconds(self) -> f32 {
        match self {
            Self::Fast => 0.06,
            Self::Medium => 0.18,
            Self::Slow => 0.5,
        }
    }
}

/// The spectrum of what plays: levels in dBFS for bands spaced evenly on a logarithmic scale from 20 Hz to 20 kHz,
/// before the equalizer (the app adds its curve for the sound after it), and the peaks they reached.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SpectrumLevels {
    pub levels: Vec<f32>,
    pub peaks: Vec<f32>,
}

/// How the visualizer renders.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct VisualizerSettings {
    /// Frames per second (1–120; the display's rate caps it); 0 for Auto, the frame rate and resolution each
    /// preset runs at on this device.
    pub fps: u32,
    /// The display's refresh rate, for Auto; 0 if unknown.
    pub display_hz: f32,
    /// Seconds a preset stays before the next blends in; 0 keeps it until changed.
    pub preset_seconds: f32,
    /// Seconds the blend takes; 0 cuts.
    pub transition_seconds: f32,
    /// Milliseconds the picture waits for the sound (up to 1000), for outputs heard late such as Bluetooth.
    pub delay_ms: u32,
    pub oscilloscope: OscilloscopeSettings,
    pub waterfall: WaterfallSettings,
    /// The longest side of the preset's picture in pixels, scaled up to the window; 0: the window's.
    pub max_side: u32,
}

/// Colours of the oscilloscope and the waterfall, from quiet (dark) to loud (bright).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum VisualizerScheme {
    Phosphor,
    Amber,
    Ice,
    Fire,
    Magma,
    Viridis,
    Rainbow,
    Gray,
    /// Two colours of the cover that plays, as 0xRRGGBB.
    Cover {
        dark: u32,
        bright: u32,
    },
}

/// What the oscilloscope shows: the middle of both channels, left above right, or left against right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum OscilloscopeView {
    Wave,
    Stereo,
    Xy,
}

/// How long the oscilloscope's trace glows after.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Afterglow {
    Off,
    Short,
    Long,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct OscilloscopeSettings {
    pub view: OscilloscopeView,
    pub afterglow: Afterglow,
    pub grid: bool,
    /// A thicker trace.
    pub bold: bool,
    pub scheme: VisualizerScheme,
}

/// The spectrum waterfall: frequency across, time running down (on a wide screen, from right to left).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct WaterfallSettings {
    /// Seconds the picture shows (1–60).
    pub seconds: f32,
    pub scheme: VisualizerScheme,
}

/// The colours of `scheme` from quiet to loud: 256 times red, green, blue and alpha.
#[uniffi::export]
pub fn visualizer_scheme_colours(scheme: VisualizerScheme) -> Vec<u8> {
    infrasonic_visualizer::scheme_colours(scheme.into())
}

impl From<VisualizerScheme> for infrasonic_visualizer::Scheme {
    fn from(s: VisualizerScheme) -> Self {
        use infrasonic_visualizer::Scheme as S;
        let rgb = |c: u32| [(c >> 16) as u8, (c >> 8) as u8, c as u8];
        match s {
            VisualizerScheme::Phosphor => S::Phosphor,
            VisualizerScheme::Amber => S::Amber,
            VisualizerScheme::Ice => S::Ice,
            VisualizerScheme::Fire => S::Fire,
            VisualizerScheme::Magma => S::Magma,
            VisualizerScheme::Viridis => S::Viridis,
            VisualizerScheme::Rainbow => S::Rainbow,
            VisualizerScheme::Gray => S::Gray,
            VisualizerScheme::Cover { dark, bright } => S::Cover {
                dark: rgb(dark),
                bright: rgb(bright),
            },
        }
    }
}

impl VisualizerSettings {
    pub(crate) fn to_visualizer(&self) -> infrasonic_visualizer::Settings {
        let finite = |v: f32, max: f32| {
            if v.is_finite() {
                v.clamp(0.0, max)
            } else {
                0.0
            }
        };
        infrasonic_visualizer::Settings {
            fps: if self.fps == 0 {
                0
            } else {
                self.fps.clamp(1, 120)
            },
            display_hz: finite(self.display_hz, 480.0),
            preset_seconds: finite(self.preset_seconds, 3600.0),
            transition_seconds: finite(self.transition_seconds, 30.0),
            delay_ms: self.delay_ms,
            oscilloscope: infrasonic_visualizer::OscilloscopeSettings {
                view: match self.oscilloscope.view {
                    OscilloscopeView::Wave => infrasonic_visualizer::ScopeView::Wave,
                    OscilloscopeView::Stereo => infrasonic_visualizer::ScopeView::Stereo,
                    OscilloscopeView::Xy => infrasonic_visualizer::ScopeView::Xy,
                },
                afterglow: match self.oscilloscope.afterglow {
                    Afterglow::Off => infrasonic_visualizer::Afterglow::Off,
                    Afterglow::Short => infrasonic_visualizer::Afterglow::Short,
                    Afterglow::Long => infrasonic_visualizer::Afterglow::Long,
                },
                grid: self.oscilloscope.grid,
                bold: self.oscilloscope.bold,
                scheme: self.oscilloscope.scheme.into(),
            },
            waterfall: infrasonic_visualizer::WaterfallSettings {
                seconds: finite(self.waterfall.seconds, 60.0).max(1.0),
                scheme: self.waterfall.scheme.into(),
            },
            max_side: self.max_side,
        }
    }
}

/// Which presets the visualizer plays, and how. Presets are named by their path in the collection, such as
/// `Fractal/Name.milk`, or `builtin:oscilloscope` and `builtin:waterfall`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct VisualizerOrder {
    /// The presets to play, in their order; `None` plays all, sorted, and the scenes after them if `scenes_in_all`.
    pub list: Option<Vec<String>>,
    /// Each preset once, in random order, before one comes again.
    pub shuffle: bool,
    /// Presets left out of every list.
    pub skipped: Vec<String>,
    pub scenes_in_all: bool,
}

impl From<VisualizerOrder> for infrasonic_visualizer::Order {
    fn from(o: VisualizerOrder) -> Self {
        Self {
            list: o.list,
            shuffle: o.shuffle,
            skipped: o.skipped,
            scenes_in_all: o.scenes_in_all,
        }
    }
}

/// The songs waiting to be downloaded (see [`crate::Infrasonic::queue_downloads`]).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DownloadQueue {
    /// In order: the songs asked for, then the favorites.
    pub songs: Vec<Song>,
    /// The song downloading now.
    pub current: Option<String>,
    /// Downloaded and failed since the queue was last empty.
    pub done: u32,
    pub failed: u32,
    /// The songs that could not be downloaded, until they are tried again
    /// ([`crate::Infrasonic::retry_downloads`]).
    pub failed_songs: Vec<Song>,
}

impl From<offline::State> for DownloadQueue {
    fn from(s: offline::State) -> Self {
        Self {
            songs: songs(&s.songs),
            current: s.current,
            done: s.done,
            failed: s.failed,
            failed_songs: songs(&s.failed_songs),
        }
    }
}

/// How [`crate::Infrasonic::run_downloads`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DownloadRun {
    /// No song is left.
    Done,
    /// Only favorites are left, and they wait for a network that is not metered.
    WaitForWifi,
    /// The server could not be reached; the song at hand stays queued.
    Retry,
}

impl From<offline::Run> for DownloadRun {
    fn from(r: offline::Run) -> Self {
        match r {
            offline::Run::Done => Self::Done,
            offline::Run::WaitForWifi => Self::WaitForWifi,
            offline::Run::Retry => Self::Retry,
        }
    }
}

/// The settings of the scenes, the oscilloscope and the waterfall.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SceneSettings {
    pub oscilloscope: OscilloscopeSettings,
    pub waterfall: WaterfallSettings,
}

/// The scenes as Settings › Visualizer sets them, with `cover`'s colours for the cover scheme
/// (see `infrasonic_visualizer::scenes`).
#[uniffi::export]
pub fn scene_settings(
    visualizer: infrasonic_core::settings::Visualizer,
    cover: Option<crate::CoverColours>,
) -> SceneSettings {
    let rgb = |c: u32| [(c >> 16) as u8, (c >> 8) as u8, c as u8];
    let cover = cover.map(|c| (rgb(c.dark), rgb(c.bright)));
    let (o, w) = infrasonic_visualizer::scenes(&visualizer, cover);
    let scheme = |s: infrasonic_visualizer::Scheme| {
        use infrasonic_visualizer::Scheme as S;
        let packed = |c: [u8; 3]| u32::from_be_bytes([0, c[0], c[1], c[2]]);
        match s {
            S::Phosphor => VisualizerScheme::Phosphor,
            S::Amber => VisualizerScheme::Amber,
            S::Ice => VisualizerScheme::Ice,
            S::Fire => VisualizerScheme::Fire,
            S::Magma => VisualizerScheme::Magma,
            S::Viridis => VisualizerScheme::Viridis,
            S::Rainbow => VisualizerScheme::Rainbow,
            S::Gray => VisualizerScheme::Gray,
            S::Cover { dark, bright } => VisualizerScheme::Cover {
                dark: packed(dark),
                bright: packed(bright),
            },
        }
    };
    SceneSettings {
        oscilloscope: OscilloscopeSettings {
            view: match o.view {
                infrasonic_visualizer::ScopeView::Wave => OscilloscopeView::Wave,
                infrasonic_visualizer::ScopeView::Stereo => OscilloscopeView::Stereo,
                infrasonic_visualizer::ScopeView::Xy => OscilloscopeView::Xy,
            },
            afterglow: match o.afterglow {
                infrasonic_visualizer::Afterglow::Off => Afterglow::Off,
                infrasonic_visualizer::Afterglow::Short => Afterglow::Short,
                infrasonic_visualizer::Afterglow::Long => Afterglow::Long,
            },
            grid: o.grid,
            bold: o.bold,
            scheme: scheme(o.scheme),
        },
        waterfall: WaterfallSettings {
            seconds: w.seconds,
            scheme: scheme(w.scheme),
        },
    }
}

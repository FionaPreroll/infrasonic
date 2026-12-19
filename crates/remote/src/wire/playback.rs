// SPDX-License-Identifier: GPL-3.0-only
//! What the TV plays, as it travels to the phones: the engine's events and state in types of
//! the protocol's own.
//!
//! Protocol version 1 sent the engine's types unchanged, so their JSON is the format, and these
//! types keep it: a phone of version 1 reads what a TV sends it, and a phone reads what a TV of
//! version 1 sends. Unlike the engine's types they let a newer side add things. An event or a
//! value this side does not know arrives as `Unknown`, and a missing field gets its default,
//! where the engine's types failed and the phone closed the connection.
//!
//! The TV converts from the engine with an exhaustive match: a new event or field of the engine
//! does not build until it has its place here, so it cannot change the protocol unnoticed. The
//! phone converts back for its app ([`crate::TvState`]).

use infrasonic_engine as engine;
use serde::{Deserialize, Serialize};

/// Playback state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayState {
    #[default]
    Stopped,
    Buffering,
    Playing,
    Paused,
    /// A state of a newer TV: the phone keeps the one it had.
    #[serde(other)]
    Unknown,
}

/// What repeats when a song ends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
    /// A mode of a newer app: kept as it was.
    #[serde(other)]
    Unknown,
}

/// An event of the TV's engine, as far as phones care.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Event {
    StateChanged(PlayState),
    /// `None` when playback stopped.
    TrackChanged(Option<QueueEntry>),
    QueueChanged,
    Position {
        position: f64,
        #[serde(default)]
        duration: Option<f64>,
    },
    VolumeChanged(u8),
    RepeatChanged(RepeatMode),
    QueueEnded,
    Error(String),
    /// A song could not be played; after the `Error` that says why. Since version 2.
    Unplayable {
        track: Track,
        #[serde(default)]
        damaged: bool,
    },
    /// An event of a newer TV, or one this side cannot read: the status that comes with it
    /// still counts. A TV never sends it; written, it is `null`, which reads as it again.
    #[serde(untagged)]
    Unknown(Skipped),
}

/// What a side skips: it reads anything and writes nothing (`null`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skipped;

impl<'de> Deserialize<'de> for Skipped {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(d).map(|_| Self)
    }
}

impl Serialize for Skipped {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_unit()
    }
}

impl Event {
    /// What the phones get of an engine event; `None` for what only the TV keeps.
    pub fn from_engine(event: &engine::Event) -> Option<Self> {
        use engine::Event as E;
        Some(match event {
            E::StateChanged(s) => Self::StateChanged((*s).into()),
            E::TrackChanged(entry) => Self::TrackChanged(entry.as_ref().map(Into::into)),
            E::QueueChanged => Self::QueueChanged,
            E::Position { position, duration } => Self::Position {
                position: *position,
                duration: *duration,
            },
            E::VolumeChanged(v) => Self::VolumeChanged(*v),
            E::RepeatChanged(r) => Self::RepeatChanged((*r).into()),
            E::QueueEnded => Self::QueueEnded,
            E::Error(message) => Self::Error(message.clone()),
            E::Unplayable { track, damaged } => Self::Unplayable {
                track: track.into(),
                damaged: *damaged,
            },
            // The TV keeps its own resume points.
            E::ResumePoint { .. } => return None,
        })
    }

    /// The engine's event for the phone's app; `None` for one it cannot show.
    pub fn into_engine(self) -> Option<engine::Event> {
        use engine::Event as E;
        Some(match self {
            Self::StateChanged(s) => E::StateChanged(s.known()?),
            Self::TrackChanged(entry) => E::TrackChanged(entry.map(Into::into)),
            Self::QueueChanged => E::QueueChanged,
            Self::Position { position, duration } => E::Position { position, duration },
            Self::VolumeChanged(v) => E::VolumeChanged(v),
            Self::RepeatChanged(r) => E::RepeatChanged(r.known()?),
            Self::QueueEnded => E::QueueEnded,
            Self::Error(message) => E::Error(message),
            Self::Unplayable { track, damaged } => E::Unplayable {
                track: track.into(),
                damaged,
            },
            Self::Unknown(_) => return None,
        })
    }

    /// The oldest protocol version whose phones read this event. From version 2 on, phones
    /// skip events they do not know, so a new event stays at 2 and needs no new version.
    pub fn since(&self) -> u32 {
        match self {
            Self::Unplayable { .. } | Self::Unknown(_) => 2,
            Self::StateChanged(_)
            | Self::TrackChanged(_)
            | Self::QueueChanged
            | Self::Position { .. }
            | Self::VolumeChanged(_)
            | Self::RepeatChanged(_)
            | Self::QueueEnded
            | Self::Error(_) => 1,
        }
    }
}

/// The state of the TV's engine. Fields a peer leaves out get their defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub state: PlayState,
    pub current: Option<QueueEntry>,
    pub current_index: Option<u32>,
    pub position: f64,
    pub duration: Option<f64>,
    pub volume: u8,
    pub repeat: RepeatMode,
    pub queue: Vec<QueueEntry>,
    pub underruns: u64,
    pub replay_gain_db: Option<f32>,
}

impl Snapshot {
    /// The engine's state; with the queue only if `queue`, which only whole states carry.
    pub fn from_engine(s: &engine::Snapshot, queue: bool) -> Self {
        let engine::Snapshot {
            state,
            current,
            current_index,
            position,
            duration,
            volume,
            repeat,
            queue: entries,
            underruns,
            replay_gain_db,
        } = s;
        Self {
            state: (*state).into(),
            current: current.as_ref().map(Into::into),
            current_index: current_index.and_then(|i| u32::try_from(i).ok()),
            position: *position,
            duration: *duration,
            volume: *volume,
            repeat: (*repeat).into(),
            queue: match queue {
                true => entries.iter().map(Into::into).collect(),
                false => Vec::new(),
            },
            underruns: *underruns,
            replay_gain_db: *replay_gain_db,
        }
    }

    /// The engine's state for the phone's app; what it does not know stays as in `before`.
    pub fn into_engine(self, before: &engine::Snapshot) -> engine::Snapshot {
        engine::Snapshot {
            state: self.state.known().unwrap_or(before.state),
            current: self.current.map(Into::into),
            current_index: self.current_index.map(|i| i as usize),
            position: self.position,
            duration: self.duration,
            volume: self.volume,
            repeat: self.repeat.known().unwrap_or(before.repeat),
            queue: std::sync::Arc::new(self.queue.into_iter().map(Into::into).collect()),
            underruns: self.underruns,
            replay_gain_db: self.replay_gain_db,
        }
    }
}

/// A song in the queue.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QueueEntry {
    /// Unique within the TV's queue.
    pub uid: u64,
    pub track: Track,
}

/// What a phone shows of a song. The ReplayGain values the engine's track carries stay on the
/// TV; a phone of version 1 takes their absence as none.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Seconds.
    pub duration: Option<f64>,
    pub suffix: Option<String>,
    pub content_type: Option<String>,
    pub cover_art: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    /// Kbit/s.
    pub bit_rate: Option<u32>,
    pub album_id: Option<String>,
    pub artist_id: Option<String>,
    pub starred: bool,
    /// 1–5.
    pub rating: Option<u8>,
}

impl From<engine::PlayState> for PlayState {
    fn from(s: engine::PlayState) -> Self {
        use engine::PlayState as E;
        match s {
            E::Stopped => Self::Stopped,
            E::Buffering => Self::Buffering,
            E::Playing => Self::Playing,
            E::Paused => Self::Paused,
        }
    }
}

impl PlayState {
    fn known(self) -> Option<engine::PlayState> {
        use engine::PlayState as E;
        Some(match self {
            Self::Stopped => E::Stopped,
            Self::Buffering => E::Buffering,
            Self::Playing => E::Playing,
            Self::Paused => E::Paused,
            Self::Unknown => return None,
        })
    }
}

impl From<engine::RepeatMode> for RepeatMode {
    fn from(r: engine::RepeatMode) -> Self {
        use engine::RepeatMode as E;
        match r {
            E::Off => Self::Off,
            E::All => Self::All,
            E::One => Self::One,
        }
    }
}

impl RepeatMode {
    /// The engine's mode; `None` for one of a newer app.
    pub fn known(self) -> Option<engine::RepeatMode> {
        use engine::RepeatMode as E;
        Some(match self {
            Self::Off => E::Off,
            Self::All => E::All,
            Self::One => E::One,
            Self::Unknown => return None,
        })
    }
}

impl From<&engine::QueueEntry> for QueueEntry {
    fn from(e: &engine::QueueEntry) -> Self {
        let engine::QueueEntry { uid, track } = e;
        Self {
            uid: *uid,
            track: track.into(),
        }
    }
}

impl From<QueueEntry> for engine::QueueEntry {
    fn from(e: QueueEntry) -> Self {
        Self {
            uid: e.uid,
            track: e.track.into(),
        }
    }
}

impl From<&engine::Track> for Track {
    fn from(t: &engine::Track) -> Self {
        let engine::Track {
            id,
            title,
            artist,
            album,
            duration,
            suffix,
            content_type,
            cover_art,
            track_number,
            disc_number,
            year,
            genre,
            bit_rate,
            album_id,
            artist_id,
            starred,
            rating,
            replay_gain: _,
        } = t;
        Self {
            id: id.clone(),
            title: title.clone(),
            artist: artist.clone(),
            album: album.clone(),
            duration: *duration,
            suffix: suffix.clone(),
            content_type: content_type.clone(),
            cover_art: cover_art.clone(),
            track_number: *track_number,
            disc_number: *disc_number,
            year: *year,
            genre: genre.clone(),
            bit_rate: *bit_rate,
            album_id: album_id.clone(),
            artist_id: artist_id.clone(),
            starred: *starred,
            rating: *rating,
        }
    }
}

impl From<Track> for engine::Track {
    fn from(t: Track) -> Self {
        Self {
            id: t.id,
            title: t.title,
            artist: t.artist,
            album: t.album,
            duration: t.duration,
            suffix: t.suffix,
            content_type: t.content_type,
            cover_art: t.cover_art,
            track_number: t.track_number,
            disc_number: t.disc_number,
            year: t.year,
            genre: t.genre,
            bit_rate: t.bit_rate,
            album_id: t.album_id,
            artist_id: t.artist_id,
            starred: t.starred,
            rating: t.rating,
            replay_gain: None,
        }
    }
}

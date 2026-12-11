// SPDX-License-Identifier: GPL-3.0-only
//! The comforts of playback from `infrasonic_core::comfort`: spoken-word detection, speeds, the
//! sleep timer and the equalizer presets.

use infrasonic_core::comfort::{self, Sleep};
use parking_lot::Mutex;

/// Whether a song is spoken word (see `infrasonic_core::comfort::is_spoken`).
#[uniffi::export]
pub fn is_spoken(
    media_type: Option<String>,
    genre: Option<String>,
    duration_secs: Option<f64>,
    long_minutes: u32,
) -> bool {
    comfort::is_spoken(
        media_type.as_deref(),
        genre.as_deref(),
        duration_secs,
        long_minutes,
    )
}

/// Speeds offered in the player.
#[uniffi::export]
pub fn speeds() -> Vec<f32> {
    comfort::SPEEDS.to_vec()
}

/// "1.25×", "2×".
#[uniffi::export]
pub fn speed_label(speed: f32) -> String {
    comfort::speed_label(speed)
}

/// A built-in equalizer preset: its id and the gains of the ten bands in dB.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct EqPresetGains {
    pub id: String,
    pub gains: Vec<f32>,
}

#[uniffi::export]
pub fn eq_presets() -> Vec<EqPresetGains> {
    comfort::EQ_PRESETS
        .iter()
        .map(|(id, gains)| EqPresetGains {
            id: id.to_string(),
            gains: gains.to_vec(),
        })
        .collect()
}

/// What the sleep timer does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SleepMode {
    Off,
    /// Pause at this time (milliseconds of the app's clock), after fading out.
    At {
        ends_at: u64,
    },
    /// Pause when the song playing now ends.
    EndOfSong,
}

/// The sleep timer (see `infrasonic_core::comfort::SleepTimer`); the app keeps the time.
#[derive(Debug, uniffi::Object)]
pub struct SleepClock(Mutex<comfort::SleepTimer>);

#[uniffi::export]
impl SleepClock {
    #[uniffi::constructor]
    pub fn new(fade_ms: u64) -> Self {
        Self(Mutex::new(comfort::SleepTimer::new(fade_ms)))
    }

    pub fn mode(&self) -> SleepMode {
        match self.0.lock().mode() {
            Sleep::Off => SleepMode::Off,
            Sleep::At(ends_at) => SleepMode::At { ends_at },
            Sleep::EndOfSong => SleepMode::EndOfSong,
        }
    }

    pub fn fade_from(&self) -> Option<u64> {
        self.0.lock().fade_from()
    }

    /// Returns whether "pause after this song" goes off.
    pub fn start(&self, now: u64, minutes: u32) -> bool {
        self.0.lock().start(now, minutes)
    }

    pub fn end_of_song(&self) {
        self.0.lock().end_of_song();
    }

    /// Returns whether "pause after this song" goes off.
    pub fn cancel(&self) -> bool {
        self.0.lock().cancel()
    }

    pub fn on_paused(&self) {
        self.0.lock().on_paused();
    }

    pub fn remaining(&self, now: u64) -> Option<u64> {
        self.0.lock().remaining(now)
    }

    /// The share of the volume at `now`; `None`: pause now and put the volume back.
    pub fn volume_at(&self, now: u64) -> Option<f32> {
        self.0.lock().volume_at(now)
    }
}

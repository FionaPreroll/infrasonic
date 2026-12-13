// SPDX-License-Identifier: GPL-3.0-only
//! The settings of Playback and of Offline and storage (SET-order) that the terminal player
//! changes in Settings: their names, their values and the steps between them. The values follow
//! the Android app's choices; a value set in `config.toml` that is not among them steps on to
//! one of them.

use infrasonic_core::Config;
use infrasonic_core::settings::ReplayGainSetting;

use crate::t;

/// One setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    BitRate,
    Format,
    ReplayGain,
    Preamp,
    Fallback,
    PreventClipping,
    Crossfade,
    Resume,
    Scrobble,
    SyncQueue,
    SeekStep,
    RandomSongs,
    AutoFavorites,
    DownloadBitRate,
    Preload,
    SongCache,
}

/// Settings › Playback, in the order of the Android app.
pub const PLAYBACK: [Key; 12] = [
    Key::BitRate,
    Key::Format,
    Key::ReplayGain,
    Key::Preamp,
    Key::Fallback,
    Key::PreventClipping,
    Key::Crossfade,
    Key::Resume,
    Key::Scrobble,
    Key::SyncQueue,
    Key::SeekStep,
    Key::RandomSongs,
];

/// Settings › Offline and storage.
pub const OFFLINE: [Key; 4] = [
    Key::AutoFavorites,
    Key::DownloadBitRate,
    Key::Preload,
    Key::SongCache,
];

const BIT_RATES: [u32; 8] = [0, 320, 256, 192, 160, 128, 96, 64];
const FORMATS: [&str; 4] = ["opus", "mp3", "aac", ""];
const REPLAY_GAIN: [ReplayGainSetting; 4] = [
    ReplayGainSetting::Auto,
    ReplayGainSetting::Off,
    ReplayGainSetting::Track,
    ReplayGainSetting::Album,
];
const CROSSFADE: [f32; 7] = [0.0, 2.0, 4.0, 6.0, 8.0, 10.0, 12.0];
const RESUME: [u32; 6] = [0, 5, 10, 15, 30, 60];
const SEEK_STEPS: [u32; 5] = [5, 10, 15, 30, 60];
const RANDOM_SONGS: [u32; 6] = [10, 25, 50, 100, 200, 500];
const PRELOAD: [u32; 5] = [0, 1, 2, 3, 5];
/// No 0: without the cache, nothing can be kept offline.
const CACHE_MB: [u64; 6] = [512, 1024, 2048, 4096, 8192, 16384];

/// What a setting shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    On(bool),
    Text(String),
}

impl Key {
    pub fn name(self) -> &'static str {
        match self {
            Self::BitRate => t!("settings.bit_rate"),
            Self::Format => t!("settings.format"),
            Self::ReplayGain => t!("settings.replay_gain"),
            Self::Preamp => t!("settings.replay_gain_preamp"),
            Self::Fallback => t!("settings.replay_gain_fallback"),
            Self::PreventClipping => t!("settings.prevent_clipping"),
            Self::Crossfade => t!("settings.crossfade"),
            Self::Resume => t!("settings.resume_long"),
            Self::Scrobble => t!("settings.scrobble"),
            Self::SyncQueue => t!("settings.sync_queue"),
            Self::SeekStep => t!("settings.seek_step"),
            Self::RandomSongs => t!("settings.random_songs"),
            Self::AutoFavorites => t!("settings.auto_favorites"),
            Self::DownloadBitRate => t!("settings.bit_rate_download"),
            Self::Preload => t!("settings.preload"),
            Self::SongCache => t!("settings.song_cache"),
        }
    }

    /// Changes only at the next start of the player.
    pub fn at_start(self) -> bool {
        matches!(
            self,
            Self::Scrobble | Self::SyncQueue | Self::Preload | Self::SongCache
        )
    }

    pub fn value(self, c: &Config) -> Value {
        let (p, o) = (&c.playback, &c.offline);
        let text = match self {
            Self::PreventClipping => return Value::On(p.prevent_clipping),
            Self::Scrobble => return Value::On(p.scrobble),
            Self::SyncQueue => return Value::On(p.sync_queue),
            Self::AutoFavorites => return Value::On(o.auto_favorites),
            Self::BitRate => bit_rate(p.max_bit_rate),
            Self::Format => match p.format.as_str() {
                "" => t!("settings.format_server").into(),
                f => f.to_uppercase(),
            },
            Self::ReplayGain => match p.replay_gain {
                ReplayGainSetting::Auto => t!("settings.replay_gain_auto"),
                ReplayGainSetting::Off => t!("settings.off"),
                ReplayGainSetting::Track => t!("settings.replay_gain_track"),
                ReplayGainSetting::Album => t!("settings.replay_gain_album"),
            }
            .into(),
            Self::Preamp => format!("{:+.1} dB", p.replay_gain_preamp),
            Self::Fallback => format!("{:+.1} dB", p.replay_gain_fallback),
            Self::Crossfade if p.crossfade_secs == 0.0 => t!("settings.crossfade_off").into(),
            Self::Crossfade => t!("settings.seconds", s = p.crossfade_secs),
            Self::Resume if p.resume_after_minutes == 0 => t!("settings.off").into(),
            Self::Resume => t!("settings.resume_long_from", n = p.resume_after_minutes),
            Self::SeekStep => t!("settings.seconds", s = p.seek_step),
            Self::RandomSongs => t!("settings.local_songs", n = p.random_songs),
            Self::DownloadBitRate => match o.download_bit_rate {
                None => t!("settings.as_streaming").into(),
                Some(k) => bit_rate(k),
            },
            Self::Preload if p.preload_songs == 0 => t!("settings.off").into(),
            Self::Preload => p.preload_songs.to_string(),
            Self::SongCache => megabytes(o.cache_mb),
        };
        Value::Text(text)
    }

    /// Go `by` values on (1) or back (-1), round the end.
    pub fn step(self, c: &mut Config, by: isize) {
        let (p, o) = (&mut c.playback, &mut c.offline);
        match self {
            Self::PreventClipping => p.prevent_clipping = !p.prevent_clipping,
            Self::Scrobble => p.scrobble = !p.scrobble,
            Self::SyncQueue => p.sync_queue = !p.sync_queue,
            Self::AutoFavorites => o.auto_favorites = !o.auto_favorites,
            Self::BitRate => p.max_bit_rate = cycle(&BIT_RATES, p.max_bit_rate, by),
            Self::Format => p.format = cycle(&FORMATS, p.format.as_str(), by).into(),
            Self::ReplayGain => p.replay_gain = cycle(&REPLAY_GAIN, p.replay_gain, by),
            Self::Preamp => p.replay_gain_preamp = next(&gains(), p.replay_gain_preamp, by),
            Self::Fallback => p.replay_gain_fallback = next(&gains(), p.replay_gain_fallback, by),
            Self::Crossfade => p.crossfade_secs = next(&CROSSFADE, p.crossfade_secs, by),
            Self::Resume => p.resume_after_minutes = next(&RESUME, p.resume_after_minutes, by),
            Self::SeekStep => p.seek_step = next(&SEEK_STEPS, p.seek_step, by),
            Self::RandomSongs => p.random_songs = next(&RANDOM_SONGS, p.random_songs, by),
            Self::DownloadBitRate => {
                let all: Vec<Option<u32>> = std::iter::once(None)
                    .chain(BIT_RATES.iter().copied().map(Some))
                    .collect();
                o.download_bit_rate = cycle(&all, o.download_bit_rate, by);
            }
            Self::Preload => p.preload_songs = next(&PRELOAD, p.preload_songs, by),
            Self::SongCache => o.cache_mb = next(&CACHE_MB, o.cache_mb, by),
        }
    }
}

/// The bit rate and format of the songs kept offline; `None` keeps them as they stream.
pub fn pin_quality(c: &Config) -> Option<(u32, Option<String>)> {
    c.offline
        .download_bit_rate
        .map(|kbps| (kbps, Some(c.playback.format.clone())))
}

fn bit_rate(kbps: u32) -> String {
    if kbps == 0 {
        t!("settings.original_quality").into()
    } else {
        t!("settings.kbps", n = kbps)
    }
}

pub fn megabytes(mb: u64) -> String {
    if mb >= 1024 && mb.is_multiple_of(1024) {
        format!("{} GB", mb / 1024)
    } else {
        format!("{mb} MB")
    }
}

/// −15 to +15 dB in half steps, as the Android app offers them.
fn gains() -> Vec<f32> {
    (-30..=30).map(|i| i as f32 / 2.0).collect()
}

/// The value `by` places from `current` in `values`, round the end; the first one for a value
/// not in the list.
fn cycle<T: Copy + PartialEq>(values: &[T], current: T, by: isize) -> T {
    match values.iter().position(|v| *v == current) {
        Some(i) => values[(i as isize + by).rem_euclid(values.len() as isize) as usize],
        None => values[0],
    }
}

/// Like [`cycle`] over ascending numbers; a value between two goes to the next larger one
/// forward and to the next smaller one back.
fn next<T: Copy + PartialOrd>(values: &[T], current: T, by: isize) -> T {
    if values.contains(&current) {
        return cycle(values, current, by);
    }
    let after = values
        .iter()
        .position(|v| *v > current)
        .unwrap_or(values.len()) as isize;
    let i = if by > 0 { after } else { after - 1 };
    values[i.rem_euclid(values.len() as isize) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_round_the_end() {
        assert_eq!(next(&SEEK_STEPS, 10, 1), 15);
        assert_eq!(next(&SEEK_STEPS, 60, 1), 5);
        assert_eq!(next(&SEEK_STEPS, 5, -1), 60);
        // From config.toml, between two choices.
        assert_eq!(next(&SEEK_STEPS, 12, 1), 15);
        assert_eq!(next(&SEEK_STEPS, 12, -1), 10);
        assert_eq!(next(&SEEK_STEPS, 90, 1), 5);
        assert_eq!(next(&SEEK_STEPS, 1, -1), 60);
    }

    #[test]
    fn steps_every_setting_and_back() {
        let start = Config::default();
        for key in PLAYBACK.into_iter().chain(OFFLINE) {
            let mut c = start.clone();
            key.step(&mut c, 1);
            assert_ne!(key.value(&c), key.value(&start), "{key:?}");
            key.step(&mut c, -1);
            assert_eq!(key.value(&c), key.value(&start), "{key:?}");
        }
    }

    #[test]
    fn steps_through_the_unordered_lists() {
        let mut c = Config::default();
        c.playback.max_bit_rate = 0;
        Key::BitRate.step(&mut c, 1);
        assert_eq!(c.playback.max_bit_rate, 320);
        c.playback.format = "flac".into();
        Key::Format.step(&mut c, 1);
        assert!(FORMATS.contains(&c.playback.format.as_str()));
        c.offline.download_bit_rate = None;
        Key::DownloadBitRate.step(&mut c, -1);
        assert_eq!(c.offline.download_bit_rate, Some(64));
    }

    #[test]
    fn shows_sizes_in_gigabytes() {
        assert_eq!(megabytes(512), "512 MB");
        assert_eq!(megabytes(2048), "2 GB");
        assert_eq!(megabytes(1500), "1500 MB");
    }
}

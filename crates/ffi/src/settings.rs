// SPDX-License-Identifier: GPL-3.0-only
//! The settings every player shares (`core::settings`, SET-shared) as the app sees them. The
//! core's types cross the interface as they are; only their names get a `Settings` prefix in
//! Kotlin, where `Playback` or `Theme` alone would say too little. The navigation crosses as
//! ids, which the app already reads and writes.
//!
//! The settings are kept in `settings.json`, in the core's format. An older app kept only the
//! playback settings there, in a format of its own: [`load`] takes those over.

use std::path::Path;

use infrasonic_core::settings::{
    Afterglow, Appearance, Column, Columns, Language, MAX_BYTES, Navigation, Offline, OnOpen,
    Playback, ReplayGainSetting, Scheme, ScopeView, Settings, Show, Shown, Theme, Troubleshooting,
    Visualizer,
};
use serde::{Deserialize, Serialize};

#[uniffi::remote(Record)]
pub struct Settings {
    pub version: u32,
    pub playback: Playback,
    pub appearance: Appearance,
    pub offline: Offline,
    pub visualizer: Visualizer,
    pub troubleshooting: Troubleshooting,
}

#[uniffi::remote(Record)]
#[uniffi(name = "SettingsPlayback")]
pub struct Playback {
    pub volume: u8,
    pub max_bit_rate: u32,
    pub mobile_bit_rate: Option<u32>,
    pub format: String,
    pub replay_gain: ReplayGainSetting,
    pub replay_gain_preamp: f32,
    pub replay_gain_fallback: f32,
    pub prevent_clipping: bool,
    pub crossfade_secs: f32,
    pub speed_music: f32,
    pub speed_spoken: f32,
    pub resume_after_minutes: u32,
    pub scrobble: bool,
    pub sync_queue: bool,
    pub preload_songs: u32,
    pub pause_for_others: bool,
    pub device: Option<String>,
    pub seek_step: u32,
    pub random_songs: u32,
}

#[uniffi::remote(Enum)]
pub enum ReplayGainSetting {
    Track,
    Album,
    Auto,
    Off,
}

#[uniffi::remote(Record)]
#[uniffi(name = "SettingsAppearance")]
pub struct Appearance {
    pub theme: Theme,
    pub language: Language,
    pub dynamic_color: bool,
    pub navigation: Navigation,
    pub columns: Columns,
}

/// The desktop player's columns (UI-columns); the app keeps them as they come.
#[uniffi::remote(Record)]
#[uniffi(name = "SettingsColumns")]
pub struct Columns {
    pub album: Vec<Column>,
    pub songs: Vec<Column>,
}

#[uniffi::remote(Enum)]
#[uniffi(name = "SettingsColumn")]
pub enum Column {
    Artist,
    Album,
    Year,
    Genre,
    Format,
    BitRate,
    SampleRate,
    Plays,
    Size,
    Added,
}

#[uniffi::remote(Enum)]
#[uniffi(name = "SettingsTheme")]
pub enum Theme {
    Light,
    Dark,
    Black,
    System,
}

#[uniffi::remote(Enum)]
#[uniffi(name = "SettingsLanguage")]
pub enum Language {
    En,
    De,
    Auto,
}

#[uniffi::remote(Record)]
#[uniffi(name = "SettingsTroubleshooting")]
pub struct Troubleshooting {
    pub anonymize_file_names: bool,
}

#[uniffi::remote(Record)]
#[uniffi(name = "SettingsOffline")]
pub struct Offline {
    pub offline_mode: bool,
    pub auto_favorites: bool,
    pub wifi_only: bool,
    pub download_bit_rate: Option<u32>,
    pub cache_mb: u64,
}

#[uniffi::remote(Record)]
#[uniffi(name = "SettingsVisualizer")]
pub struct Visualizer {
    pub on_open: OnOpen,
    pub landscape_full: bool,
    pub keep_on: bool,
    pub hide_bars: bool,
    pub second_screen: bool,
    pub screen: String,
    pub screen_title: Show,
    pub rest: u8,
    pub touch: u8,
    pub title: u8,
    pub shade: u8,
    pub timeout: u8,
    pub first_touch_shows: bool,
    pub cover_in_full: bool,
    pub over_notch: bool,
    pub wallpaper: bool,
    pub wallpaper_screen: String,
    pub wallpaper_fps: u32,
    pub wallpaper_on_battery: bool,
    pub wallpaper_keeps_running: bool,
    pub battery: Show,
    pub bluetooth_battery: bool,
    pub seconds: u32,
    pub blend: u32,
    pub new_on_song: bool,
    pub hd: bool,
    pub fps: u32,
    pub show_fps: bool,
    pub saver: bool,
    pub delay_ms: u32,
    pub scope_view: ScopeView,
    pub afterglow: Afterglow,
    pub grid: bool,
    pub bold: bool,
    pub scope_scheme: Scheme,
    pub fall_seconds: u32,
    pub fall_scheme: Scheme,
    pub fall_labels: bool,
    pub scenes_in_all: bool,
    pub collection_updates: bool,
}

#[uniffi::remote(Enum)]
#[uniffi(name = "SettingsOnOpen")]
pub enum OnOpen {
    Cover,
    InCover,
    Large,
    Full,
    Last,
}

#[uniffi::remote(Enum)]
#[uniffi(name = "SettingsShow")]
pub enum Show {
    Never,
    Always,
    Sometimes,
}

#[uniffi::remote(Enum)]
#[uniffi(name = "SettingsScopeView")]
pub enum ScopeView {
    Stereo,
    Xy,
    Wave,
}

#[uniffi::remote(Enum)]
#[uniffi(name = "SettingsAfterglow")]
pub enum Afterglow {
    Off,
    Long,
    Short,
}

#[uniffi::remote(Enum)]
#[uniffi(name = "SettingsScheme")]
pub enum Scheme {
    Phosphor,
    Amber,
    Ice,
    Fire,
    Magma,
    Viridis,
    Rainbow,
    Cover,
    Gray,
}

/// The navigation (NAV-config) as ids of `core::settings::Section` and `AlbumList`, in the
/// user's order, a hidden one with a leading `-`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NavigationIds {
    pub sections: Vec<String>,
    pub album_lists: Vec<String>,
}

uniffi::custom_type!(Navigation, NavigationIds, {
    remote,
    lower: |n| ids(&n),
    try_lift: |ids| Ok(navigation(&ids)),
});

fn ids(n: &Navigation) -> NavigationIds {
    NavigationIds {
        sections: n.sections.iter().map(id).collect(),
        album_lists: n.album_lists.iter().map(id).collect(),
    }
}

/// `albums`, or `-albums` while hidden.
fn id<T: Serialize>(s: &Shown<T>) -> String {
    let name = serde_json::to_value(&s.id)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    if s.shown { name } else { format!("-{name}") }
}

/// Unknown ids are dropped and missing ones added, as when the core loads its settings.
fn navigation(ids: &NavigationIds) -> Navigation {
    fn entries(ids: &[String]) -> Vec<serde_json::Value> {
        ids.iter()
            .map(|i| {
                let hidden = i.starts_with('-');
                serde_json::json!({ "id": i.trim_start_matches('-'), "shown": !hidden })
            })
            .collect()
    }
    let raw = serde_json::json!({
        "sections": entries(&ids.sections),
        "album_lists": entries(&ids.album_lists),
    });
    serde_json::from_value(raw).unwrap_or_default()
}

/// The settings as the app saves them, or as an older app left them; the defaults if there are
/// none.
pub(crate) fn load(path: &Path) -> Settings {
    let Ok(bytes) = std::fs::read(path) else {
        return Settings::default().fixed();
    };
    if bytes.len() > MAX_BYTES {
        tracing::warn!("ignoring {}: too large", path.display());
        return Settings::default().fixed();
    }
    // The old format first: the core's takes any object.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Old(OldSettings),
        Settings(Box<Settings>),
    }
    match serde_json::from_slice(&bytes) {
        Ok(Stored::Settings(s)) => s.fixed(),
        Ok(Stored::Old(old)) => old.into_settings(),
        Err(e) => {
            tracing::warn!("ignoring {}: {e}", path.display());
            Settings::default().fixed()
        }
    }
}

/// The playback settings an older app kept. Its quality came from the app's own settings, which
/// the app takes over itself.
#[derive(Deserialize)]
struct OldSettings {
    scrobble: bool,
    replay_gain: ReplayGainSetting,
    replay_gain_preamp: f32,
    replay_gain_fallback: f32,
    prevent_clipping: bool,
    cache_mb: u64,
    preload_songs: u32,
    crossfade_secs: f32,
    resume_after_minutes: u32,
}

impl OldSettings {
    fn into_settings(self) -> Settings {
        let mut s = Settings::default();
        s.playback = Playback {
            scrobble: self.scrobble,
            replay_gain: self.replay_gain,
            replay_gain_preamp: self.replay_gain_preamp,
            replay_gain_fallback: self.replay_gain_fallback,
            prevent_clipping: self.prevent_clipping,
            preload_songs: self.preload_songs,
            crossfade_secs: self.crossfade_secs,
            resume_after_minutes: self.resume_after_minutes,
            ..s.playback
        };
        s.offline.cache_mb = self.cache_mb;
        s.fixed()
    }
}

/// The settings every player starts with.
#[uniffi::export]
pub fn default_settings() -> Settings {
    Settings::default().fixed()
}

/// The values the settings pages offer, the same on every player (`core::settings::choices`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SettingChoices {
    pub bit_rates: Vec<u32>,
    pub formats: Vec<String>,
    pub crossfade_secs: Vec<f32>,
    pub resume_minutes: Vec<u32>,
    pub seek_steps: Vec<u32>,
    pub random_songs: Vec<u32>,
    pub preload_songs: Vec<u32>,
    pub cache_mb: Vec<u64>,
    pub gain_step_db: f32,
}

#[uniffi::export]
pub fn setting_choices() -> SettingChoices {
    use infrasonic_core::settings::choices as c;
    SettingChoices {
        bit_rates: c::BIT_RATES.to_vec(),
        formats: c::FORMATS.map(String::from).to_vec(),
        crossfade_secs: c::CROSSFADE_SECS.to_vec(),
        resume_minutes: c::RESUME_MINUTES.to_vec(),
        seek_steps: c::SEEK_STEPS.to_vec(),
        random_songs: c::RANDOM_SONGS.to_vec(),
        preload_songs: c::PRELOAD_SONGS.to_vec(),
        cache_mb: c::CACHE_MB.to_vec(),
        gain_step_db: c::GAIN_STEP_DB,
    }
}

#[cfg(test)]
mod tests {
    use infrasonic_core::settings::{AlbumList, Section};

    use super::*;

    #[test]
    fn the_navigation_crosses_as_ids() {
        let mut n = Navigation::default();
        n.set_shown(Section::Songs, false);
        n.move_section(Section::Genres, 0);
        n.set_album_list_shown(AlbumList::Random, false);
        assert_eq!(navigation(&ids(&n)), n);

        let ids = NavigationIds {
            sections: vec!["-artists".into(), "warp".into(), "albums".into()],
            album_lists: vec![],
        };
        let n = navigation(&ids);
        assert_eq!(n.sections[0].id, Section::Artists);
        assert!(!n.sections[0].shown);
        assert_eq!(n.sections[1].id, Section::Albums);
        assert_eq!(n.sections.len(), Section::ALL.len());
        assert_eq!(n.album_lists.len(), AlbumList::ALL.len());
    }

    #[test]
    fn the_old_playback_settings_are_taken_over() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{"volume":100,"scrobble":false,"quality":{"max_bit_rate":192,"format":"opus"},
               "pin_quality":null,"replay_gain":"album","replay_gain_preamp":2.5,
               "replay_gain_fallback":-1.0,"prevent_clipping":false,"cache_mb":512,
               "preload_songs":3,"crossfade_secs":4.0,"resume_after_minutes":0}"#,
        )
        .expect("write");
        let s = load(&path);
        assert!(!s.playback.scrobble);
        assert_eq!(s.playback.replay_gain, ReplayGainSetting::Album);
        assert_eq!(s.playback.replay_gain_preamp, 2.5);
        assert!(!s.playback.prevent_clipping);
        assert_eq!(s.offline.cache_mb, 512);
        assert_eq!(s.playback.crossfade_secs, 4.0);
        assert_eq!(s.playback.resume_after_minutes, 0);
        assert_eq!(s.version, Settings::VERSION);

        std::fs::write(&path, serde_json::to_vec(&s).expect("json")).expect("write");
        assert_eq!(load(&path), s);
        std::fs::write(&path, b"not json").expect("write");
        assert_eq!(load(&path), Settings::default().fixed());
    }
}

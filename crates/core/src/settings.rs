// SPDX-License-Identifier: GPL-3.0-only
//! The settings every player shares (`docs/features.md`, SET-shared): one schema with defaults
//! and limits, grouped as the settings pages show them ([`Group`]), and the navigation the user
//! arranges (NAV-config). The players only store it, as JSON or TOML; nothing here touches a file,
//! so the web player uses it too.
//!
//! Settings written by a newer player load in an older one: unknown fields, values and sections
//! are dropped, missing ones take their defaults. [`Settings::fixed`] brings every value into its
//! range after loading.

use std::ops::RangeInclusive;

use serde::de::IntoDeserializer;
use serde::de::value::StrDeserializer;
use serde::{Deserialize, Serialize};

/// The largest stored settings a player reads; anything longer is not settings.
pub const MAX_BYTES: usize = 64 * 1024;

/// The groups of the settings pages, in the order every player shows them (SET-order).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Playback,
    Visualizer,
    Appearance,
    Offline,
    Local,
    Servers,
    Devices,
    Troubleshooting,
    About,
}

impl Group {
    pub const ALL: [Self; 9] = [
        Self::Playback,
        Self::Visualizer,
        Self::Appearance,
        Self::Offline,
        Self::Local,
        Self::Servers,
        Self::Devices,
        Self::Troubleshooting,
        Self::About,
    ];
}

/// Which ReplayGain value to apply.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReplayGainSetting {
    Track,
    Album,
    /// Album gain while an album plays in order, track gain otherwise.
    Auto,
    #[default]
    #[serde(other)]
    Off,
}

impl From<ReplayGainSetting> for infrasonic_engine::ReplayGainMode {
    fn from(s: ReplayGainSetting) -> Self {
        match s {
            ReplayGainSetting::Off => Self::Off,
            ReplayGainSetting::Track => Self::Track,
            ReplayGainSetting::Album => Self::Album,
            ReplayGainSetting::Auto => Self::Auto,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
    /// Dark with black grounds, for OLED screens.
    Black,
    #[default]
    #[serde(other)]
    System,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    En,
    De,
    /// The system's, English where it is neither English nor German.
    #[default]
    #[serde(other)]
    Auto,
}

impl Language {
    /// `auto`, `en` or `de`, as the settings store it.
    pub fn code(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::En => "en",
            Self::De => "de",
        }
    }
}

/// Everything the players share.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The schema's version, for changes that defaults alone cannot carry.
    pub version: u32,
    pub playback: Playback,
    pub appearance: Appearance,
    pub offline: Offline,
    pub visualizer: Visualizer,
    pub troubleshooting: Troubleshooting,
}

impl Settings {
    pub const VERSION: u32 = 1;

    /// These settings with every value in its range and the navigation complete.
    pub fn fixed(mut self) -> Self {
        self.version = Self::VERSION;
        self.playback = self.playback.fixed();
        self.offline = self.offline.fixed();
        self.visualizer = self.visualizer.fixed();
        self.appearance.navigation = self.appearance.navigation.fixed();
        self
    }
}

/// Settings › Playback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playback {
    /// 0–100.
    pub volume: u8,
    /// Highest bit rate in kbit/s, 0 for the original files.
    pub max_bit_rate: u32,
    /// The bit rate on a mobile network; `None` takes `max_bit_rate`.
    pub mobile_bit_rate: Option<u32>,
    /// Transcoding target when a bit rate applies, such as `opus`; empty lets the server choose.
    pub format: String,
    pub replay_gain: ReplayGainSetting,
    /// Added to the ReplayGain value, in dB.
    pub replay_gain_preamp: f32,
    /// Gain for songs without ReplayGain values, in dB.
    pub replay_gain_fallback: f32,
    pub prevent_clipping: bool,
    /// Seconds over which songs fade into each other, 0 for gapless.
    pub crossfade_secs: f32,
    pub speed_music: f32,
    /// Speed of podcasts and audio books.
    pub speed_spoken: f32,
    /// Tracks at least this many minutes long start where they were left; 0 turns it off.
    pub resume_after_minutes: u32,
    pub scrobble: bool,
    /// Restore the queue saved on the server and save it while playing.
    pub sync_queue: bool,
    /// Songs after the next one that are loaded in advance.
    pub preload_songs: u32,
    /// Pause while another app plays (where the system tells).
    pub pause_for_others: bool,
    /// The output device by name; `None` for the system's.
    pub device: Option<String>,
    /// Seconds a seek key jumps.
    pub seek_step: u32,
    /// Songs that "random songs" adds.
    pub random_songs: u32,
}

pub const VOLUME: RangeInclusive<u8> = 0..=100;
pub const BIT_RATE: RangeInclusive<u32> = 0..=3000;
pub const GAIN_DB: RangeInclusive<f32> = -15.0..=15.0;
pub const CROSSFADE_SECS: RangeInclusive<f32> = 0.0..=12.0;
pub const SPEED: RangeInclusive<f32> = 0.5..=3.0;
pub const RESUME_MINUTES: RangeInclusive<u32> = 0..=600;
pub const PRELOAD_SONGS: RangeInclusive<u32> = 0..=10;
pub const SEEK_STEP: RangeInclusive<u32> = 1..=600;
pub const RANDOM_SONGS: RangeInclusive<u32> = 1..=500;
const FORMAT_LEN: usize = 16;
const DEVICE_LEN: usize = 256;

impl Default for Playback {
    fn default() -> Self {
        Self {
            volume: 80,
            max_bit_rate: 0,
            mobile_bit_rate: None,
            format: String::new(),
            replay_gain: ReplayGainSetting::Auto,
            replay_gain_preamp: 0.0,
            replay_gain_fallback: 0.0,
            prevent_clipping: true,
            crossfade_secs: 0.0,
            speed_music: 1.0,
            speed_spoken: 1.0,
            resume_after_minutes: 15,
            scrobble: true,
            sync_queue: true,
            preload_songs: 2,
            pause_for_others: true,
            device: None,
            seek_step: 10,
            random_songs: 50,
        }
    }
}

impl Playback {
    /// These settings with every value in its range.
    pub fn fixed(self) -> Self {
        let d = Self::default();
        let format = if self.format.len() <= FORMAT_LEN
            && self.format.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            self.format
        } else {
            d.format
        };
        Self {
            volume: clamp(self.volume, VOLUME),
            max_bit_rate: clamp(self.max_bit_rate, BIT_RATE),
            mobile_bit_rate: self.mobile_bit_rate.map(|b| clamp(b, BIT_RATE)),
            format,
            replay_gain_preamp: clamp_f(self.replay_gain_preamp, GAIN_DB, d.replay_gain_preamp),
            replay_gain_fallback: clamp_f(
                self.replay_gain_fallback,
                GAIN_DB,
                d.replay_gain_fallback,
            ),
            crossfade_secs: clamp_f(self.crossfade_secs, CROSSFADE_SECS, d.crossfade_secs),
            speed_music: clamp_f(self.speed_music, SPEED, d.speed_music),
            speed_spoken: clamp_f(self.speed_spoken, SPEED, d.speed_spoken),
            resume_after_minutes: clamp(self.resume_after_minutes, RESUME_MINUTES),
            preload_songs: clamp(self.preload_songs, PRELOAD_SONGS),
            device: self.device.filter(|d| d.len() <= DEVICE_LEN),
            seek_step: clamp(self.seek_step, SEEK_STEP),
            random_songs: clamp(self.random_songs, RANDOM_SONGS),
            ..self
        }
    }

    /// The bit rate songs stream in, in kbit/s: on a metered network (mobile data) the mobile one.
    pub fn stream_bit_rate(&self, metered: bool) -> u32 {
        match self.mobile_bit_rate {
            Some(kbps) if metered => kbps,
            _ => self.max_bit_rate,
        }
    }

    /// ReplayGain settings for the engine.
    pub fn replay_gain_config(&self) -> infrasonic_engine::ReplayGainConfig {
        infrasonic_engine::ReplayGainConfig {
            mode: self.replay_gain.into(),
            preamp_db: self.replay_gain_preamp,
            fallback_db: self.replay_gain_fallback,
            prevent_clipping: self.prevent_clipping,
        }
    }
}

/// Settings › Appearance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub theme: Theme,
    pub language: Language,
    /// Colours from the wallpaper, where the system offers them.
    pub dynamic_color: bool,
    /// Left out of what is written while it is the default, which keeps files short.
    #[serde(skip_serializing_if = "Navigation::is_default")]
    pub navigation: Navigation,
    /// Left out while none are chosen.
    #[serde(skip_serializing_if = "Columns::is_default")]
    pub columns: Columns,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            language: Language::Auto,
            dynamic_color: false,
            navigation: Navigation::default(),
            columns: Columns::default(),
        }
    }
}

/// Settings › Troubleshooting.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Troubleshooting {
    /// The error report shows no paths, so no file names, folders or user names
    /// ([`crate::diagnostics::anonymize`]); the log the player shows keeps them.
    pub anonymize_file_names: bool,
}

/// Settings › Offline and storage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Offline {
    /// Play only what is kept on the device, even with a connection.
    pub offline_mode: bool,
    /// Keep the favourite songs offline by themselves.
    pub auto_favorites: bool,
    /// Download only over Wi-Fi, where the system tells.
    pub wifi_only: bool,
    /// Bit rate of songs kept offline; `None` keeps them as they stream.
    pub download_bit_rate: Option<u32>,
    /// Size of the song cache in MiB; 0 turns it off. Songs kept offline do not count.
    pub cache_mb: u64,
}

pub const CACHE_MB: RangeInclusive<u64> = 0..=1024 * 1024;

impl Default for Offline {
    fn default() -> Self {
        Self {
            offline_mode: false,
            auto_favorites: false,
            wifi_only: true,
            download_bit_rate: None,
            cache_mb: 2048,
        }
    }
}

impl Offline {
    /// These settings with every value in its range.
    pub fn fixed(self) -> Self {
        Self {
            download_bit_rate: self.download_bit_rate.map(|b| clamp(b, BIT_RATE)),
            cache_mb: clamp(self.cache_mb, CACHE_MB),
            ..self
        }
    }

    /// The bit rate songs are kept offline in: their own, or the one they stream in on Wi-Fi.
    pub fn keep_bit_rate(&self, playback: &Playback) -> u32 {
        self.download_bit_rate.unwrap_or(playback.max_bit_rate)
    }
}

/// The values the settings pages offer, the same on every player. Each lies within its setting's
/// limits; a value set in a file between them shows as the nearest.
pub mod choices {
    /// Bit rates in kbit/s, 0 for the files as they are.
    pub const BIT_RATES: [u32; 8] = [0, 320, 256, 192, 160, 128, 96, 64];
    /// Formats the server converts to; empty lets it choose.
    pub const FORMATS: [&str; 4] = ["opus", "mp3", "aac", ""];
    /// Seconds over which songs fade into each other, 0 for gapless.
    pub const CROSSFADE_SECS: [f32; 7] = [0.0, 2.0, 4.0, 6.0, 8.0, 10.0, 12.0];
    /// From how many minutes on tracks start where they were left, 0 never.
    pub const RESUME_MINUTES: [u32; 6] = [0, 5, 10, 15, 30, 60];
    /// Seconds a seek key jumps.
    pub const SEEK_STEPS: [u32; 5] = [5, 10, 15, 30, 60];
    /// Songs that "random songs" adds.
    pub const RANDOM_SONGS: [u32; 6] = [10, 25, 50, 100, 200, 500];
    /// Songs after the next one loaded in advance, 0 none.
    pub const PRELOAD_SONGS: [u32; 5] = [0, 1, 2, 3, 5];
    /// Sizes of the song cache in MiB, 0 for none.
    pub const CACHE_MB: [u64; 7] = [0, 512, 1024, 2048, 4096, 8192, 16384];
    /// The step of the ReplayGain gains, in dB.
    pub const GAIN_STEP_DB: f32 = 0.5;
}

/// What the player shows when it opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnOpen {
    Cover,
    /// The visualizer in the cover.
    InCover,
    Large,
    Full,
    /// What it showed last.
    #[default]
    #[serde(other)]
    Last,
}

/// When the full-screen visualizer and a second screen show the song's title or the battery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Show {
    Never,
    Always,
    /// The title for a while when a song starts; the battery below 20 %.
    #[serde(other)]
    Sometimes,
}

/// What the oscilloscope draws.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScopeView {
    /// The left channel above the right one.
    Stereo,
    /// Left against right.
    Xy,
    /// The middle of both channels.
    #[default]
    #[serde(other)]
    Wave,
}

/// How long the oscilloscope's trace glows after.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Afterglow {
    Off,
    Long,
    #[default]
    #[serde(other)]
    Short,
}

/// Colours of the oscilloscope and the waterfall; `Cover` takes the playing cover's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scheme {
    Phosphor,
    Amber,
    Ice,
    Fire,
    Magma,
    Viridis,
    Rainbow,
    Cover,
    #[serde(other)]
    Gray,
}

/// Settings › Visualizer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Visualizer {
    pub on_open: OnOpen,
    /// Full screen while a phone lies on its side.
    pub landscape_full: bool,
    /// The screen stays on while the visualizer shows.
    pub keep_on: bool,
    /// Full screen hides the system's bars.
    pub hide_bars: bool,
    /// A second screen (cable, mirroring) shows the visualizer while the app is open.
    pub second_screen: bool,
    /// The screen full screen opens on, by its name; empty for the window's own.
    pub screen: String,
    pub screen_title: Show,
    /// How much the full-screen controls show, in percent: after a while, after a touch, the
    /// title and the bar apart from the buttons, and the shade behind them.
    pub rest: u8,
    pub touch: u8,
    pub title: u8,
    pub shade: u8,
    /// Seconds after a touch until the controls go back to `rest`.
    pub timeout: u8,
    /// A touch on invisible controls only shows them.
    pub first_touch_shows: bool,
    /// A small cover beside the title in full screen.
    pub cover_in_full: bool,
    /// Full screen also fills the strip beside the camera notch of a MacBook (desktop player).
    pub over_notch: bool,
    /// While music plays, the visualizer draws on the desktop, behind the windows and icons (desktop
    /// player on macOS).
    pub wallpaper: bool,
    /// The screen it draws on, by its name; empty for the main one.
    pub wallpaper_screen: String,
    /// Its frames a second.
    pub wallpaper_fps: u32,
    /// It also draws while the laptop runs on its battery.
    pub wallpaper_on_battery: bool,
    /// While it is on, closing the window leaves the player running.
    pub wallpaper_keeps_running: bool,
    pub battery: Show,
    /// The battery of the Bluetooth output as well.
    pub bluetooth_battery: bool,
    /// Seconds a preset stays, 0 until changed by hand.
    pub seconds: u32,
    /// Tenths of a second one preset blends into the next.
    pub blend: u32,
    /// A new preset with every new song.
    pub new_on_song: bool,
    /// The display's full resolution instead of at most 1280 pixels.
    pub hd: bool,
    /// Frames a second, 0 for as fast as each preset runs well.
    pub fps: u32,
    pub show_fps: bool,
    /// 15 frames a second at half the resolution.
    pub saver: bool,
    /// Milliseconds the picture waits for the sound, besides the latency the player measures.
    pub delay_ms: u32,
    pub scope_view: ScopeView,
    pub afterglow: Afterglow,
    pub grid: bool,
    pub bold: bool,
    pub scope_scheme: Scheme,
    /// Seconds the waterfall shows.
    pub fall_seconds: u32,
    pub fall_scheme: Scheme,
    pub fall_labels: bool,
    /// The oscilloscope and the waterfall come up among all presets.
    pub scenes_in_all: bool,
    /// Look for a newer preset collection.
    pub collection_updates: bool,
}

pub const PERCENT: RangeInclusive<u8> = 0..=100;
pub const TIMEOUT_SECS: RangeInclusive<u8> = 1..=60;
pub const PRESET_SECONDS: RangeInclusive<u32> = 0..=3600;
pub const BLEND_TENTHS: RangeInclusive<u32> = 0..=100;
pub const FPS: RangeInclusive<u32> = 0..=120;
pub const WALLPAPER_FPS: RangeInclusive<u32> = 1..=120;
pub const DELAY_MS: RangeInclusive<u32> = 0..=500;
pub const FALL_SECONDS: RangeInclusive<u32> = 1..=60;

impl Default for Visualizer {
    fn default() -> Self {
        Self {
            on_open: OnOpen::Last,
            landscape_full: true,
            keep_on: true,
            hide_bars: true,
            second_screen: true,
            screen: String::new(),
            screen_title: Show::Sometimes,
            rest: 0,
            touch: 100,
            title: 100,
            shade: 40,
            timeout: 4,
            first_touch_shows: true,
            cover_in_full: false,
            over_notch: true,
            wallpaper: false,
            wallpaper_screen: String::new(),
            wallpaper_fps: 30,
            wallpaper_on_battery: false,
            wallpaper_keeps_running: true,
            battery: Show::Sometimes,
            bluetooth_battery: false,
            seconds: 30,
            blend: 25,
            new_on_song: false,
            hd: false,
            fps: 0,
            show_fps: false,
            saver: false,
            delay_ms: 0,
            scope_view: ScopeView::Wave,
            afterglow: Afterglow::Short,
            grid: false,
            bold: false,
            scope_scheme: Scheme::Phosphor,
            fall_seconds: 10,
            fall_scheme: Scheme::Magma,
            fall_labels: true,
            scenes_in_all: true,
            collection_updates: false,
        }
    }
}

impl Visualizer {
    /// These settings with every value in its range.
    pub fn fixed(self) -> Self {
        Self {
            rest: clamp(self.rest, PERCENT),
            touch: clamp(self.touch, PERCENT),
            title: clamp(self.title, PERCENT),
            shade: clamp(self.shade, PERCENT),
            timeout: clamp(self.timeout, TIMEOUT_SECS),
            seconds: clamp(self.seconds, PRESET_SECONDS),
            blend: clamp(self.blend, BLEND_TENTHS),
            fps: clamp(self.fps, FPS),
            wallpaper_fps: clamp(self.wallpaper_fps, WALLPAPER_FPS),
            delay_ms: clamp(self.delay_ms, DELAY_MS),
            fall_seconds: clamp(self.fall_seconds, FALL_SECONDS),
            ..self
        }
    }
}

/// The sections of the navigation (NAV-structure), in their default order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Albums,
    Artists,
    Songs,
    Genres,
    Playlists,
    Folders,
    Local,
    Podcasts,
    Radio,
    Shares,
    Bookmarks,
    Offline,
}

impl Section {
    pub const ALL: [Self; 12] = [
        Self::Albums,
        Self::Artists,
        Self::Songs,
        Self::Genres,
        Self::Playlists,
        Self::Folders,
        Self::Local,
        Self::Podcasts,
        Self::Radio,
        Self::Shares,
        Self::Bookmarks,
        Self::Offline,
    ];
}

/// The lists under Albums, in their default order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlbumList {
    All,
    Random,
    Favorites,
    TopRated,
    Newest,
    Recent,
    Frequent,
}

impl AlbumList {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Random,
        Self::Favorites,
        Self::TopRated,
        Self::Newest,
        Self::Recent,
        Self::Frequent,
    ];
}

/// A section or album list, and whether the user shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown<T> {
    pub id: T,
    pub shown: bool,
}

/// The sections and album lists in the user's order (NAV-config).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "RawNavigation")]
pub struct Navigation {
    pub sections: Vec<Shown<Section>>,
    pub album_lists: Vec<Shown<AlbumList>>,
    /// The album lists below Albums in a sidebar are folded away.
    pub albums_folded: bool,
}

impl Default for Navigation {
    /// Every section and list, shown, in their default order.
    fn default() -> Self {
        Self {
            sections: Vec::new(),
            album_lists: Vec::new(),
            albums_folded: false,
        }
        .fixed()
    }
}

impl Navigation {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Each section and list once, the missing ones shown at the end, at least one section shown.
    fn fixed(self) -> Self {
        let mut sections = complete(self.sections, &Section::ALL);
        if !sections.iter().any(|s| s.shown) {
            sections[0].shown = true;
        }
        Self {
            sections,
            album_lists: complete(self.album_lists, &AlbumList::ALL),
            albums_folded: self.albums_folded,
        }
    }

    /// The sections to show, in order, of those `offered` (by the server and the platform).
    pub fn visible(&self, offered: impl Fn(Section) -> bool) -> Vec<Section> {
        self.sections
            .iter()
            .filter(|s| s.shown && offered(s.id))
            .map(|s| s.id)
            .collect()
    }

    /// The album lists to show, in order.
    pub fn visible_album_lists(&self) -> Vec<AlbumList> {
        self.album_lists
            .iter()
            .filter(|l| l.shown)
            .map(|l| l.id)
            .collect()
    }

    /// Shows or hides `section`. The last shown section stays: false if it was refused.
    pub fn set_shown(&mut self, section: Section, shown: bool) -> bool {
        let others = self.sections.iter().any(|s| s.shown && s.id != section);
        if !shown && !others {
            return false;
        }
        for s in &mut self.sections {
            if s.id == section {
                s.shown = shown;
            }
        }
        true
    }

    /// Moves `section` to position `to` (clamped to the end).
    pub fn move_section(&mut self, section: Section, to: usize) {
        move_to(&mut self.sections, section, to);
    }

    pub fn set_album_list_shown(&mut self, list: AlbumList, shown: bool) {
        for l in &mut self.album_lists {
            if l.id == list {
                l.shown = shown;
            }
        }
    }

    pub fn move_album_list(&mut self, list: AlbumList, to: usize) {
        move_to(&mut self.album_lists, list, to);
    }
}

/// Stored navigation: ids as text, so that sections of a newer player load as nothing.
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawNavigation {
    sections: Vec<RawShown>,
    album_lists: Vec<RawShown>,
    albums_folded: bool,
}

#[derive(Deserialize)]
struct RawShown {
    id: String,
    shown: bool,
}

/// At most this many stored entries are looked at, whatever the file holds.
const MAX_ENTRIES: usize = 64;

fn known<T: for<'de> Deserialize<'de>>(raw: Vec<RawShown>) -> Vec<Shown<T>> {
    raw.into_iter()
        .take(MAX_ENTRIES)
        .filter_map(|r| {
            let id: StrDeserializer<'_, serde::de::value::Error> =
                r.id.as_str().into_deserializer();
            Some(Shown {
                id: T::deserialize(id).ok()?,
                shown: r.shown,
            })
        })
        .collect()
}

impl From<RawNavigation> for Navigation {
    fn from(raw: RawNavigation) -> Self {
        Self {
            sections: known(raw.sections),
            album_lists: known(raw.album_lists),
            albums_folded: raw.albums_folded,
        }
        .fixed()
    }
}

/// What a list of songs can show beside a song's number, title and length (UI-columns).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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

impl Column {
    /// Every column, in the order they stand in a list.
    pub const ALL: [Self; 10] = [
        Self::Artist,
        Self::Album,
        Self::Year,
        Self::Genre,
        Self::Format,
        Self::BitRate,
        Self::SampleRate,
        Self::Plays,
        Self::Size,
        Self::Added,
    ];
}

/// The columns chosen for the album page and for the other lists of songs, each in the order of [`Column::ALL`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "RawColumns")]
pub struct Columns {
    pub album: Vec<Column>,
    pub songs: Vec<Column>,
}

impl Columns {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Shows `column` on the album page (`album`) or in the other lists, or no longer.
    pub fn set(&mut self, album: bool, column: Column, on: bool) {
        let list = if album {
            &mut self.album
        } else {
            &mut self.songs
        };
        list.retain(|c| *c != column);
        if on {
            list.push(column);
        }
        *list = in_order(list);
    }
}

/// `columns` once each, in the order of [`Column::ALL`].
fn in_order(columns: &[Column]) -> Vec<Column> {
    Column::ALL
        .into_iter()
        .filter(|c| columns.contains(c))
        .collect()
}

/// Stored columns: names as text, so that a column of a newer player loads as nothing.
#[derive(Default, Deserialize)]
#[serde(default)]
struct RawColumns {
    album: Vec<String>,
    songs: Vec<String>,
}

impl From<RawColumns> for Columns {
    fn from(raw: RawColumns) -> Self {
        let known = |names: Vec<String>| {
            let columns: Vec<Column> = names
                .iter()
                .take(MAX_ENTRIES)
                .filter_map(|n| {
                    let name: StrDeserializer<'_, serde::de::value::Error> =
                        n.as_str().into_deserializer();
                    Column::deserialize(name).ok()
                })
                .collect();
            in_order(&columns)
        };
        Self {
            album: known(raw.album),
            songs: known(raw.songs),
        }
    }
}

/// `entries` without repeats, with the ids of `all` it lacks added, shown, at the end.
fn complete<T: Copy + PartialEq>(entries: Vec<Shown<T>>, all: &[T]) -> Vec<Shown<T>> {
    let mut out: Vec<Shown<T>> = Vec::with_capacity(all.len());
    for e in entries {
        if !out.iter().any(|o| o.id == e.id) {
            out.push(e);
        }
    }
    for &id in all {
        if !out.iter().any(|o| o.id == id) {
            out.push(Shown { id, shown: true });
        }
    }
    out
}

fn move_to<T: PartialEq>(entries: &mut Vec<Shown<T>>, id: T, to: usize) {
    if let Some(from) = entries.iter().position(|e| e.id == id) {
        let e = entries.remove(from);
        entries.insert(to.min(entries.len()), e);
    }
}

fn clamp<T: PartialOrd + Copy>(v: T, range: RangeInclusive<T>) -> T {
    if v < *range.start() {
        *range.start()
    } else if v > *range.end() {
        *range.end()
    } else {
        v
    }
}

/// `v` in `range`; `default` for NaN.
fn clamp_f(v: f32, range: RangeInclusive<f32>, default: f32) -> f32 {
    if v.is_nan() { default } else { clamp(v, range) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_follow_the_catalogue() {
        let names: Vec<String> = Group::ALL
            .iter()
            .map(|g| serde_json::to_string(g).unwrap_or_default())
            .collect();
        assert_eq!(
            names.join(","),
            r#""playback","visualizer","appearance","offline","local","servers","devices","troubleshooting","about""#
        );
    }

    #[test]
    fn empty_settings_are_the_defaults() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s.fixed(), Settings::default().fixed());
        assert_eq!(Settings::default().fixed().version, Settings::VERSION);
    }

    #[test]
    fn settings_survive_a_round_trip_through_json_and_toml() {
        let mut s = Settings::default().fixed();
        s.playback.crossfade_secs = 4.0;
        s.appearance.theme = Theme::Black;
        s.appearance.navigation.move_section(Section::Genres, 1);
        s.appearance.navigation.set_shown(Section::Radio, false);
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
        let toml = toml::to_string(&s).unwrap();
        assert_eq!(toml::from_str::<Settings>(&toml).unwrap(), s);
    }

    #[test]
    fn values_out_of_range_are_brought_into_it() {
        let s: Settings = serde_json::from_str(
            r#"{"playback": {"volume": 250, "replay_gain_preamp": 99, "speed_music": 0.1,
                "crossfade_secs": -3, "preload_songs": 1000, "format": "../../etc"},
                "offline": {"cache_mb": 99999999999},
                "visualizer": {"shade": 200, "timeout": 0, "fps": 1000, "delay_ms": 9000,
                    "scope_scheme": "fire", "on_open": "in_cover"}}"#,
        )
        .unwrap();
        let s = s.fixed();
        assert_eq!(s.playback.volume, 100);
        assert_eq!(s.playback.replay_gain_preamp, 15.0);
        assert_eq!(s.playback.speed_music, 0.5);
        assert_eq!(s.playback.crossfade_secs, 0.0);
        assert_eq!(s.playback.preload_songs, 10);
        assert_eq!(s.playback.format, "");
        assert_eq!(s.offline.cache_mb, *CACHE_MB.end());
        assert_eq!(s.visualizer.shade, 100);
        assert_eq!(s.visualizer.timeout, 1);
        assert_eq!(s.visualizer.fps, 120);
        assert_eq!(s.visualizer.delay_ms, 500);
        assert_eq!(s.visualizer.scope_scheme, Scheme::Fire);
        assert_eq!(s.visualizer.on_open, OnOpen::InCover);
        let p = Playback {
            speed_spoken: f32::NAN,
            ..Playback::default()
        };
        assert_eq!(p.fixed().speed_spoken, 1.0);
    }

    #[test]
    fn a_newer_players_settings_load() {
        let s: Settings = serde_json::from_str(
            r#"{"version": 7, "future": {"x": 1}, "playback": {"volume": 50, "new_thing": true},
                "appearance": {"theme": "dark", "navigation": {"sections": [
                    {"id": "holograms", "shown": true}, {"id": "genres", "shown": true},
                    {"id": "albums", "shown": false}]}}}"#,
        )
        .unwrap();
        assert_eq!(s.playback.volume, 50);
        assert_eq!(s.appearance.theme, Theme::Dark);
        let t: Settings = serde_json::from_str(
            r#"{"appearance": {"theme": "sepia"}, "playback": {"replay_gain": "smart"},
                "visualizer": {"scope_scheme": "neon", "afterglow": "eternal"}}"#,
        )
        .unwrap();
        assert_eq!(t.appearance.theme, Theme::System);
        assert_eq!(t.playback.replay_gain, ReplayGainSetting::Off);
        assert_eq!(t.visualizer.scope_scheme, Scheme::Gray);
        assert_eq!(t.visualizer.afterglow, Afterglow::Short);
        let nav = &s.appearance.navigation;
        assert_eq!(nav.sections.len(), Section::ALL.len());
        assert_eq!(
            nav.sections[0],
            Shown {
                id: Section::Genres,
                shown: true
            }
        );
        assert_eq!(
            nav.sections[1],
            Shown {
                id: Section::Albums,
                shown: false
            }
        );
        assert_eq!(nav.album_lists.len(), AlbumList::ALL.len());
    }

    #[test]
    fn navigation_keeps_each_section_once_and_one_shown() {
        let nav: Navigation = serde_json::from_str(
            r#"{"sections": [{"id": "songs", "shown": false}, {"id": "songs", "shown": true}],
                "album_lists": []}"#,
        )
        .unwrap();
        assert_eq!(
            nav.sections[0],
            Shown {
                id: Section::Songs,
                shown: false
            }
        );
        assert_eq!(
            nav.sections
                .iter()
                .filter(|s| s.id == Section::Songs)
                .count(),
            1
        );

        let mut nav = Navigation::default();
        for s in Section::ALL {
            nav.set_shown(s, false);
        }
        assert_eq!(nav.visible(|_| true), vec![Section::Offline]);
        assert!(!nav.set_shown(Section::Offline, false));
    }

    #[test]
    fn visible_sections_follow_the_order_and_what_is_offered() {
        let mut nav = Navigation::default();
        nav.move_section(Section::Genres, 0);
        nav.move_section(Section::Albums, 99);
        nav.set_shown(Section::Playlists, false);
        let offered = |s| !matches!(s, Section::Podcasts | Section::Radio);
        let visible = nav.visible(offered);
        assert_eq!(
            &visible[..3],
            &[Section::Genres, Section::Artists, Section::Songs]
        );
        assert_eq!(visible.last(), Some(&Section::Albums));
        assert!(!visible.contains(&Section::Playlists));
        assert!(!visible.contains(&Section::Podcasts));

        nav.set_album_list_shown(AlbumList::TopRated, false);
        nav.move_album_list(AlbumList::Newest, 0);
        assert_eq!(
            nav.visible_album_lists(),
            vec![
                AlbumList::Newest,
                AlbumList::All,
                AlbumList::Random,
                AlbumList::Favorites,
                AlbumList::Recent,
                AlbumList::Frequent
            ]
        );
    }

    #[test]
    fn every_choice_is_within_its_limits() {
        let fixed = |p: Playback| p.clone().fixed() == p;
        for kbps in choices::BIT_RATES {
            assert!(fixed(Playback {
                max_bit_rate: kbps,
                mobile_bit_rate: Some(kbps),
                ..Playback::default()
            }));
        }
        for format in choices::FORMATS {
            assert!(fixed(Playback {
                format: format.into(),
                ..Playback::default()
            }));
        }
        for secs in choices::CROSSFADE_SECS {
            assert!(CROSSFADE_SECS.contains(&secs));
        }
        for v in choices::RESUME_MINUTES {
            assert!(RESUME_MINUTES.contains(&v));
        }
        for v in choices::SEEK_STEPS {
            assert!(SEEK_STEP.contains(&v));
        }
        for v in choices::RANDOM_SONGS {
            assert!(RANDOM_SONGS.contains(&v));
        }
        for v in choices::PRELOAD_SONGS {
            assert!(PRELOAD_SONGS.contains(&v));
        }
        for v in choices::CACHE_MB {
            assert!(CACHE_MB.contains(&v));
        }
        // The defaults are among the choices, so that every page shows them as they are.
        let (p, o) = (Playback::default(), Offline::default());
        assert!(choices::BIT_RATES.contains(&p.max_bit_rate));
        assert!(choices::FORMATS.contains(&p.format.as_str()));
        assert!(choices::CROSSFADE_SECS.contains(&p.crossfade_secs));
        assert!(choices::RESUME_MINUTES.contains(&p.resume_after_minutes));
        assert!(choices::SEEK_STEPS.contains(&p.seek_step));
        assert!(choices::RANDOM_SONGS.contains(&p.random_songs));
        assert!(choices::PRELOAD_SONGS.contains(&p.preload_songs));
        assert!(choices::CACHE_MB.contains(&o.cache_mb));
    }

    #[test]
    fn songs_stream_and_are_kept_in_the_bit_rate_for_the_network() {
        let mut p = Playback {
            max_bit_rate: 320,
            ..Playback::default()
        };
        let mut o = Offline::default();
        assert_eq!(
            (p.stream_bit_rate(false), p.stream_bit_rate(true)),
            (320, 320)
        );
        assert_eq!(o.keep_bit_rate(&p), 320);
        p.mobile_bit_rate = Some(96);
        assert_eq!(
            (p.stream_bit_rate(false), p.stream_bit_rate(true)),
            (320, 96)
        );
        // Kept songs follow Wi-Fi, not the network of the moment.
        assert_eq!(o.keep_bit_rate(&p), 320);
        o.download_bit_rate = Some(0);
        assert_eq!(o.keep_bit_rate(&p), 0);
    }

    #[test]
    fn stored_navigation_is_read_up_to_a_limit() {
        let many: Vec<String> = (0..10_000)
            .map(|i| format!(r#"{{"id": "s{i}", "shown": true}}"#))
            .chain([r#"{"id": "radio", "shown": false}"#.to_string()])
            .collect();
        let nav: Navigation =
            serde_json::from_str(&format!(r#"{{"sections": [{}]}}"#, many.join(","))).unwrap();
        // The radio entry lies past the limit: Radio comes back with its default.
        assert!(
            nav.sections
                .iter()
                .any(|s| s.id == Section::Radio && s.shown)
        );
        assert_eq!(nav.sections.len(), Section::ALL.len());
    }

    #[test]
    fn columns_stay_in_their_order_and_unknown_ones_load_as_nothing() {
        let mut c = Columns::default();
        c.set(false, Column::Format, true);
        c.set(false, Column::Artist, true);
        c.set(false, Column::Format, true);
        assert_eq!(c.songs, [Column::Artist, Column::Format]);
        c.set(false, Column::Artist, false);
        assert_eq!(c.songs, [Column::Format]);
        assert!(c.album.is_empty());

        let read: Columns = serde_json::from_str(
            r#"{"album": ["bit_rate", "mood", "format", "format"], "songs": ["album"]}"#,
        )
        .unwrap();
        assert_eq!(read.album, [Column::Format, Column::BitRate]);
        assert_eq!(read.songs, [Column::Album]);
        let many = vec!["\"x\""; 10_000].join(",");
        let read: Columns =
            serde_json::from_str(&format!(r#"{{"album": [{many}, "year"]}}"#)).unwrap();
        assert!(read.album.is_empty(), "past the limit");
    }

    /// The leaves of `value`, such as `playback.volume`.
    fn keys(prefix: &str, value: &serde_json::Value, out: &mut Vec<String>) {
        match value.as_object() {
            Some(map) => {
                for (k, v) in map {
                    let path = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    keys(&path, v, out);
                }
            }
            None => out.push(prefix.to_string()),
        }
    }

    #[test]
    fn every_setting_is_in_the_catalogue() {
        let catalogue = include_str!("../../../docs/features.md");
        // Feature IDs, as `- **ID**:` and in the first column of the tables.
        let ids: Vec<&str> = catalogue
            .lines()
            .filter_map(|l| {
                let l = l.strip_prefix("- **").or_else(|| l.strip_prefix("| "))?;
                l.split(['*', ' ']).next()
            })
            .collect();
        let (_, table) = catalogue
            .split_once("## Settings in the schema")
            .expect("the catalogue lists the settings");
        let mut listed = Vec::new();
        for row in table.lines().filter(|l| l.starts_with("| `")) {
            let cells: Vec<&str> = row.split('|').map(str::trim).collect();
            let (settings, id) = (cells[1], cells[2]);
            assert!(
                ids.contains(&id),
                "{id} is not a feature in docs/features.md"
            );
            listed.extend(settings.split('`').skip(1).step_by(2).map(str::to_string));
        }

        let mut s = Settings::default();
        // The default navigation and columns are left out of what is written.
        s.appearance.navigation.set_shown(Section::Radio, false);
        s.appearance.columns.set(true, Column::Format, true);
        s.appearance.columns.set(false, Column::Album, true);
        let mut schema = Vec::new();
        keys("", &serde_json::to_value(&s).unwrap(), &mut schema);
        schema.retain(|k| k != "version");

        let missing: Vec<_> = schema.iter().filter(|k| !listed.contains(k)).collect();
        let stale: Vec<_> = listed.iter().filter(|k| !schema.contains(k)).collect();
        assert!(
            missing.is_empty() && stale.is_empty(),
            "docs/features.md, Settings in the schema: missing {missing:?}, not settings {stale:?}"
        );
    }
}

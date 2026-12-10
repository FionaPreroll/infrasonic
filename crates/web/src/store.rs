// SPDX-License-Identifier: GPL-3.0-only
//! Server profiles and settings in the browser's `localStorage`. A profile keeps an API key or
//! a salted token, not the password; only the legacy login (`plain`, for servers that cannot
//! check tokens) has to keep the password itself. The settings are those every player shares
//! (`core::settings`, SET-shared) and the few only the web player has; the visualizer's part of
//! them is written by [`VisPrefs`], which also keeps what the visualizer needs in this browser.
//! The preset library has a key of its own.

use infrasonic_core::settings::{
    self as shared, Language, Navigation, OnOpen, ReplayGainSetting, Theme,
};
use infrasonic_engine::Equalizer;
use infrasonic_subsonic::Auth;
use infrasonic_visualizer::{
    Afterglow, OscilloscopeSettings, Scheme, ScopeView, WaterfallSettings,
};
use serde::{Deserialize, Serialize};

#[cfg(target_arch = "wasm32")]
use infrasonic_visualizer::library::PresetLibrary;

#[cfg(target_arch = "wasm32")]
const PROFILES: &str = "infrasonic.profiles";
#[cfg(target_arch = "wasm32")]
const SETTINGS: &str = "infrasonic.settings";
#[cfg(target_arch = "wasm32")]
const VISUALIZER: &str = "infrasonic.visualizer";
#[cfg(target_arch = "wasm32")]
const LIBRARY: &str = "infrasonic.presets";
#[cfg(target_arch = "wasm32")]
const LOG: &str = "infrasonic.log";
/// What the visualizer's Auto found on this device.
#[cfg(target_arch = "wasm32")]
const AUTO: &str = "infrasonic.visualizer-auto";

/// A saved server login.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub url: String,
    pub username: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub salt: Option<String>,
    /// Legacy servers that need the password in each request (hex encoded).
    #[serde(default)]
    pub plain: Option<String>,
}

impl Profile {
    /// A profile from what the login form asks for.
    pub fn new(url: &str, username: &str, password: &str, api_key: &str, legacy: bool) -> Self {
        let url = normalize_url(url);
        let name = url::Url::parse(&url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| url.clone());
        let mut p = Profile {
            name,
            url,
            username: username.trim().to_string(),
            api_key: None,
            token: None,
            salt: None,
            plain: None,
        };
        if !api_key.trim().is_empty() {
            p.api_key = Some(api_key.trim().to_string());
        } else if legacy {
            p.plain = Some(password.to_string());
        } else if let Auth::SaltedToken { token, salt, .. } = Auth::salted(&p.username, password) {
            p.token = Some(token);
            p.salt = Some(salt);
        }
        p
    }

    pub fn auth(&self) -> Auth {
        if let Some(k) = &self.api_key {
            return Auth::ApiKey { key: k.clone() };
        }
        if let Some(pw) = &self.plain {
            return Auth::Plain {
                username: self.username.clone(),
                password: pw.clone(),
            };
        }
        Auth::SaltedToken {
            username: self.username.clone(),
            token: self.token.clone().unwrap_or_default(),
            salt: self.salt.clone().unwrap_or_default(),
        }
    }

    /// Profiles are told apart by server and user.
    pub fn key(&self) -> String {
        format!("{}|{}", self.url, self.username)
    }
}

/// `music.example.org` → `https://music.example.org`; trailing slashes go.
pub fn normalize_url(url: &str) -> String {
    let u = url.trim().trim_end_matches('/');
    if u.contains("://") {
        u.to_string()
    } else {
        format!("https://{u}")
    }
}

/// `url` if it is safe as the target of a link: an absolute `http` or `https` URL. Links from
/// the server (share links, radio home pages) could otherwise be `javascript:` URLs that run in
/// the player's origin, next to the saved logins.
pub fn web_link(url: &str) -> Option<String> {
    let u = url::Url::parse(url.trim()).ok()?;
    matches!(u.scheme(), "http" | "https").then(|| u.to_string())
}

/// All saved profiles; the first is the one in use.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Profiles {
    pub list: Vec<Profile>,
}

impl Profiles {
    /// Put `p` first (replacing an older entry for the same server and user).
    pub fn activate(&mut self, p: Profile) {
        self.list.retain(|x| x.key() != p.key());
        self.list.insert(0, p);
    }

    pub fn remove(&mut self, key: &str) {
        self.list.retain(|x| x.key() != key);
    }

    pub fn current(&self) -> Option<&Profile> {
        self.list.first()
    }
}

/// Settings of the player: the shared schema, and what only the web player has. Its
/// `shared.visualizer` is not used in memory: [`VisPrefs`] holds and writes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(flatten)]
    pub shared: shared::Settings,
    /// `auto`, `engine` or `element`.
    pub backend: String,
    /// The equalizer's bands, and whether it is on (PLAY-eq; its presets come with the shared
    /// core).
    pub equalizer: Equalizer,
    pub equalizer_on: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shared: shared::Settings::default().fixed(),
            backend: "auto".into(),
            equalizer: Equalizer::default(),
            equalizer_on: false,
        }
    }
}

impl Settings {
    /// Settings as the browser keeps them. Those of web players before the shared schema (flat:
    /// `theme`, `volume`, …) are taken over; anything else unreadable gives the defaults.
    pub fn from_json(text: &str) -> Self {
        if text.len() > shared::MAX_BYTES {
            return Self::default();
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
            return Self::default();
        };
        let mut s = if value.get("theme").is_some_and(serde_json::Value::is_string) {
            serde_json::from_value::<Flat>(value).map_or_else(|_| Self::default(), Flat::into)
        } else {
            serde_json::from_value(value).unwrap_or_default()
        };
        s.shared = s.shared.fixed();
        s.equalizer = Equalizer::new(s.equalizer.preamp_db, &s.equalizer.gains_db);
        s
    }
}

/// The web player's settings before the shared schema.
#[derive(Deserialize)]
#[serde(default)]
struct Flat {
    theme: String,
    language: String,
    backend: String,
    max_bit_rate: u32,
    format: String,
    replay_gain: String,
    volume: u8,
    sync_queue: bool,
    scrobble: bool,
    navigation: Navigation,
}

impl Default for Flat {
    fn default() -> Self {
        let Settings { shared: d, .. } = Settings::default();
        Self {
            theme: "auto".into(),
            language: "auto".into(),
            backend: "auto".into(),
            max_bit_rate: d.playback.max_bit_rate,
            format: String::new(),
            replay_gain: "auto".into(),
            volume: d.playback.volume,
            sync_queue: d.playback.sync_queue,
            scrobble: d.playback.scrobble,
            navigation: Navigation::default(),
        }
    }
}

impl From<Flat> for Settings {
    fn from(f: Flat) -> Self {
        let mut s = Settings {
            backend: f.backend,
            ..Settings::default()
        };
        let p = &mut s.shared.playback;
        p.max_bit_rate = f.max_bit_rate;
        p.format = f.format;
        p.volume = f.volume;
        p.sync_queue = f.sync_queue;
        p.scrobble = f.scrobble;
        p.replay_gain = match f.replay_gain.as_str() {
            "off" => ReplayGainSetting::Off,
            "track" => ReplayGainSetting::Track,
            "album" => ReplayGainSetting::Album,
            _ => ReplayGainSetting::Auto,
        };
        let a = &mut s.shared.appearance;
        a.theme = match f.theme.as_str() {
            "light" => Theme::Light,
            "dark" => Theme::Dark,
            _ => Theme::System,
        };
        a.language = match f.language.as_str() {
            "en" => Language::En,
            "de" => Language::De,
            _ => Language::Auto,
        };
        a.navigation = f.navigation;
        s
    }
}

/// The colours of the oscilloscope and the waterfall as the settings keep them; the last takes
/// the cover's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SceneScheme {
    Phosphor,
    Amber,
    Ice,
    Fire,
    Magma,
    Viridis,
    Rainbow,
    Gray,
    Cover,
}

impl SceneScheme {
    pub const ALL: [Self; 9] = [
        Self::Phosphor,
        Self::Amber,
        Self::Ice,
        Self::Fire,
        Self::Magma,
        Self::Viridis,
        Self::Rainbow,
        Self::Gray,
        Self::Cover,
    ];

    /// The visualizer's scheme, with `cover`'s colours (dark, bright) for the cover scheme; gray
    /// without them.
    pub fn scheme(self, cover: Option<([u8; 3], [u8; 3])>) -> Scheme {
        match self {
            Self::Phosphor => Scheme::Phosphor,
            Self::Amber => Scheme::Amber,
            Self::Ice => Scheme::Ice,
            Self::Fire => Scheme::Fire,
            Self::Magma => Scheme::Magma,
            Self::Viridis => Scheme::Viridis,
            Self::Rainbow => Scheme::Rainbow,
            Self::Gray => Scheme::Gray,
            Self::Cover => cover.map_or(Scheme::Gray, |(dark, bright)| Scheme::Cover {
                dark,
                bright,
            }),
        }
    }

    fn from_shared(s: shared::Scheme) -> Self {
        match s {
            shared::Scheme::Phosphor => Self::Phosphor,
            shared::Scheme::Amber => Self::Amber,
            shared::Scheme::Ice => Self::Ice,
            shared::Scheme::Fire => Self::Fire,
            shared::Scheme::Magma => Self::Magma,
            shared::Scheme::Viridis => Self::Viridis,
            shared::Scheme::Rainbow => Self::Rainbow,
            shared::Scheme::Cover => Self::Cover,
            shared::Scheme::Gray => Self::Gray,
        }
    }

    fn into_shared(self) -> shared::Scheme {
        match self {
            Self::Phosphor => shared::Scheme::Phosphor,
            Self::Amber => shared::Scheme::Amber,
            Self::Ice => shared::Scheme::Ice,
            Self::Fire => shared::Scheme::Fire,
            Self::Magma => shared::Scheme::Magma,
            Self::Viridis => shared::Scheme::Viridis,
            Self::Rainbow => shared::Scheme::Rainbow,
            Self::Cover => shared::Scheme::Cover,
            Self::Gray => shared::Scheme::Gray,
        }
    }

    /// Key of its name in the locales.
    pub fn label(self) -> &'static str {
        match self {
            Self::Phosphor => "vis.scheme_phosphor",
            Self::Amber => "vis.scheme_amber",
            Self::Ice => "vis.scheme_ice",
            Self::Fire => "vis.scheme_fire",
            Self::Magma => "vis.scheme_magma",
            Self::Viridis => "vis.scheme_viridis",
            Self::Rainbow => "vis.scheme_rainbow",
            Self::Gray => "vis.scheme_gray",
            Self::Cover => "vis.scheme_cover",
        }
    }
}

/// The visualizer's settings, as the Android app has them where they make sense in a browser.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VisPrefs {
    /// The player bar shows the visualizer in its cover (the last used).
    pub in_cover: bool,
    /// What the player bar shows at the start: `last`, `cover` or `visualizer`.
    pub on_start: String,
    /// The screen stays on while the visualizer shows.
    pub keep_on: bool,
    /// The controls over the full-screen visualizer, in percent: after a while and after a
    /// touch, the title and the bar apart from the buttons, and the shade behind them;
    /// `timeout` seconds after a touch.
    pub rest: u8,
    pub touch: u8,
    pub title: u8,
    pub shade: u8,
    pub timeout: u8,
    /// A click on invisible controls only shows them.
    pub first_touch_shows: bool,
    /// A small cover beside the title in full screen.
    pub cover_in_full: bool,
    /// Seconds a preset stays, 0 = until changed by hand; tenths of a second the blend takes.
    pub seconds: u32,
    pub blend: u32,
    /// A new preset with every new song.
    pub new_on_song: bool,
    /// Render at the screen's resolution instead of at most 1280 pixels; frames a second (0: Auto, as each preset
    /// runs best on this device).
    pub hd: bool,
    pub fps: u32,
    /// Milliseconds the picture waits for the sound, besides the latency the player measures.
    pub delay_ms: u32,
    pub scope_view: ScopeView,
    pub afterglow: Afterglow,
    pub grid: bool,
    pub bold: bool,
    pub scope_scheme: SceneScheme,
    /// Seconds the waterfall shows (20, 10, 5), its colours and frequency labels.
    pub fall_seconds: u32,
    pub fall_scheme: SceneScheme,
    pub fall_labels: bool,
    /// The oscilloscope and the waterfall come up among the presets of "All".
    pub scenes_in_all: bool,
    /// Version of the full collection in the browser's storage, 0 for none.
    pub bundle: u32,
    /// Archives the user added, as they are stored.
    pub own: Vec<OwnArchive>,
}

/// A ZIP archive of presets the user added: its file name, and its name in the storage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnArchive {
    pub name: String,
    pub stored: String,
    pub presets: usize,
}

/// The longest picture delay the settings offer, as in the Android app; the visualizer itself takes up to
/// [`infrasonic_visualizer::MAX_DELAY_MS`].
pub const MAX_PICTURE_DELAY_MS: u32 = 500;

/// The name the full collection of `version` is kept under in the browser's storage.
pub fn bundle_file(version: u32) -> String {
    format!("collection-{version}.zip")
}

impl Default for VisPrefs {
    fn default() -> Self {
        Self {
            in_cover: false,
            on_start: "last".into(),
            keep_on: true,
            rest: 0,
            touch: 100,
            title: 100,
            shade: 40,
            timeout: 4,
            first_touch_shows: true,
            cover_in_full: false,
            seconds: 30,
            blend: 25,
            new_on_song: false,
            hd: false,
            fps: 0,
            delay_ms: 0,
            scope_view: ScopeView::Wave,
            afterglow: Afterglow::Short,
            grid: false,
            bold: false,
            scope_scheme: SceneScheme::Phosphor,
            fall_seconds: 10,
            fall_scheme: SceneScheme::Magma,
            fall_labels: true,
            scenes_in_all: true,
            bundle: 0,
            own: Vec::new(),
        }
    }
}

impl VisPrefs {
    /// The visualizer's settings, with `cover`'s colours for the cover scheme.
    pub fn settings(&self, cover: Option<([u8; 3], [u8; 3])>) -> infrasonic_visualizer::Settings {
        infrasonic_visualizer::Settings {
            // 0: Auto
            fps: self.fps.min(120),
            display_hz: 0.0,
            preset_seconds: self.seconds as f32,
            transition_seconds: self.blend as f32 / 10.0,
            delay_ms: self.delay_ms.min(MAX_PICTURE_DELAY_MS),
            oscilloscope: OscilloscopeSettings {
                view: self.scope_view,
                afterglow: self.afterglow,
                grid: self.grid,
                bold: self.bold,
                scheme: self.scope_scheme.scheme(cover),
            },
            waterfall: WaterfallSettings {
                seconds: self.fall_seconds.clamp(1, 60) as f32,
                scheme: self.fall_scheme.scheme(cover),
            },
            max_side: 0,
        }
    }

    /// Whether a scheme takes the cover's colours.
    pub fn uses_cover(&self) -> bool {
        self.scope_scheme == SceneScheme::Cover || self.fall_scheme == SceneScheme::Cover
    }

    /// Whether the player bar shows the visualizer at the start.
    pub fn starts_in_cover(&self) -> bool {
        match self.on_start.as_str() {
            "cover" => false,
            "visualizer" => true,
            _ => self.in_cover,
        }
    }

    /// These settings with those of the shared schema from `v`.
    pub fn with_shared(self, v: &shared::Visualizer) -> Self {
        Self {
            on_start: match v.on_open {
                OnOpen::Cover => "cover",
                OnOpen::InCover | OnOpen::Large | OnOpen::Full => "visualizer",
                OnOpen::Last => "last",
            }
            .into(),
            keep_on: v.keep_on,
            rest: v.rest,
            touch: v.touch,
            title: v.title,
            shade: v.shade,
            timeout: v.timeout,
            first_touch_shows: v.first_touch_shows,
            cover_in_full: v.cover_in_full,
            seconds: v.seconds,
            blend: v.blend,
            new_on_song: v.new_on_song,
            hd: v.hd,
            fps: v.fps,
            delay_ms: v.delay_ms.min(MAX_PICTURE_DELAY_MS),
            scope_view: match v.scope_view {
                shared::ScopeView::Wave => ScopeView::Wave,
                shared::ScopeView::Stereo => ScopeView::Stereo,
                shared::ScopeView::Xy => ScopeView::Xy,
            },
            afterglow: match v.afterglow {
                shared::Afterglow::Off => Afterglow::Off,
                shared::Afterglow::Short => Afterglow::Short,
                shared::Afterglow::Long => Afterglow::Long,
            },
            grid: v.grid,
            bold: v.bold,
            scope_scheme: SceneScheme::from_shared(v.scope_scheme),
            fall_seconds: v.fall_seconds,
            fall_scheme: SceneScheme::from_shared(v.fall_scheme),
            fall_labels: v.fall_labels,
            scenes_in_all: v.scenes_in_all,
            ..self
        }
    }

    /// `v` with what these settings have of the shared schema; the rest (the app's) stays.
    pub fn into_shared(&self, v: shared::Visualizer) -> shared::Visualizer {
        shared::Visualizer {
            on_open: match self.on_start.as_str() {
                "cover" => OnOpen::Cover,
                "visualizer" => OnOpen::InCover,
                _ => OnOpen::Last,
            },
            keep_on: self.keep_on,
            rest: self.rest,
            touch: self.touch,
            title: self.title,
            shade: self.shade,
            timeout: self.timeout,
            first_touch_shows: self.first_touch_shows,
            cover_in_full: self.cover_in_full,
            seconds: self.seconds,
            blend: self.blend,
            new_on_song: self.new_on_song,
            hd: self.hd,
            fps: self.fps,
            delay_ms: self.delay_ms,
            scope_view: match self.scope_view {
                ScopeView::Wave => shared::ScopeView::Wave,
                ScopeView::Stereo => shared::ScopeView::Stereo,
                ScopeView::Xy => shared::ScopeView::Xy,
            },
            afterglow: match self.afterglow {
                Afterglow::Off => shared::Afterglow::Off,
                Afterglow::Short => shared::Afterglow::Short,
                Afterglow::Long => shared::Afterglow::Long,
            },
            grid: self.grid,
            bold: self.bold,
            scope_scheme: self.scope_scheme.into_shared(),
            fall_seconds: self.fall_seconds,
            fall_scheme: self.fall_scheme.into_shared(),
            fall_labels: self.fall_labels,
            scenes_in_all: self.scenes_in_all,
            ..v
        }
        .fixed()
    }
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

#[cfg(target_arch = "wasm32")]
fn load<T: for<'de> Deserialize<'de> + Default>(key: &str) -> T {
    storage()
        .and_then(|s| s.get_item(key).ok().flatten())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Keep `text` under `key`; false if the browser refuses (its storage is full).
#[cfg(target_arch = "wasm32")]
fn keep(key: &str, text: &str) -> bool {
    storage().is_some_and(|s| s.set_item(key, text).is_ok())
}

#[cfg(target_arch = "wasm32")]
fn save<T: Serialize + ?Sized>(key: &str, v: &T) -> bool {
    serde_json::to_string(v).is_ok_and(|t| keep(key, &t))
}

/// The log lines of earlier visits, for the error report.
#[cfg(target_arch = "wasm32")]
pub fn load_log() -> Vec<infrasonic_core::diagnostics::Line> {
    load(LOG)
}

#[cfg(target_arch = "wasm32")]
pub fn save_log(lines: &[infrasonic_core::diagnostics::Line]) -> bool {
    save(LOG, lines)
}

#[cfg(target_arch = "wasm32")]
impl Profiles {
    pub fn load() -> Self {
        load(PROFILES)
    }
    pub fn save(&self) -> bool {
        save(PROFILES, self)
    }
}

/// The settings as stored, with the visualizer's part that [`VisPrefs`] wrote.
#[cfg(target_arch = "wasm32")]
fn stored_settings() -> Settings {
    storage()
        .and_then(|s| s.get_item(SETTINGS).ok().flatten())
        .map(|t| Settings::from_json(&t))
        .unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
impl Settings {
    pub fn load() -> Self {
        stored_settings()
    }

    /// Keeps these settings, apart from the visualizer's part, which [`VisPrefs::save`] writes.
    pub fn save(&self) -> bool {
        let mut s = self.clone();
        s.shared.visualizer = stored_settings().shared.visualizer;
        save(SETTINGS, &s)
    }
}

#[cfg(target_arch = "wasm32")]
impl VisPrefs {
    /// What this browser keeps for the visualizer, with the shared settings once they hold the
    /// visualizer's (before, they were only under its own key).
    pub fn load() -> Self {
        let own: Self = load(VISUALIZER);
        let raw = storage().and_then(|s| s.get_item(SETTINGS).ok().flatten());
        let has_shared = raw
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .is_some_and(|v| v.get("visualizer").is_some());
        if has_shared {
            own.with_shared(&stored_settings().shared.visualizer)
        } else {
            own
        }
    }

    pub fn save(&self) -> bool {
        let mut s = stored_settings();
        s.shared.visualizer = self.into_shared(s.shared.visualizer);
        save(VISUALIZER, self) && save(SETTINGS, &s)
    }
}

/// What the visualizer's Auto found, as the browser keeps it.
#[cfg(target_arch = "wasm32")]
pub fn load_auto() -> infrasonic_visualizer::AutoMemory {
    storage()
        .and_then(|s| s.get_item(AUTO).ok().flatten())
        .map(|t| infrasonic_visualizer::AutoMemory::from_json(&t))
        .unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
pub fn save_auto(memory: &infrasonic_visualizer::AutoMemory) -> bool {
    keep(AUTO, &memory.to_json())
}

/// The preset library as the browser keeps it.
#[cfg(target_arch = "wasm32")]
pub fn load_library() -> PresetLibrary {
    storage()
        .and_then(|s| s.get_item(LIBRARY).ok().flatten())
        .map(|t| PresetLibrary::from_json(&t))
        .unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
pub fn save_library(library: &PresetLibrary) -> bool {
    keep(LIBRARY, &library.to_json())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visualizer_settings_as_the_visualizer_takes_them() {
        let mut p: VisPrefs =
            serde_json::from_str("{\"fps\":60,\"delay_ms\":9000}").expect("prefs");
        assert_eq!((p.fps, p.seconds, p.on_start.as_str()), (60, 30, "last"));
        p.fall_scheme = SceneScheme::Cover;
        let s = p.settings(None);
        assert_eq!(
            (s.delay_ms, s.transition_seconds),
            (MAX_PICTURE_DELAY_MS, 2.5)
        );
        assert_eq!(s.waterfall.scheme, Scheme::Gray);
        let s = p.settings(Some(([1, 2, 3], [4, 5, 6])));
        assert_eq!(
            s.waterfall.scheme,
            Scheme::Cover {
                dark: [1, 2, 3],
                bright: [4, 5, 6]
            }
        );
        assert!(p.uses_cover() && !p.starts_in_cover());
        p.on_start = "visualizer".into();
        assert!(p.starts_in_cover());
    }

    #[test]
    fn profiles_keep_no_password() {
        let p = Profile::new("music.example.org/", "me", "secret", "", false);
        assert_eq!(p.url, "https://music.example.org");
        assert_eq!(p.name, "music.example.org");
        let json = serde_json::to_string(&p).expect("json");
        assert!(!json.contains("secret"), "{json}");
        match p.auth() {
            Auth::SaltedToken {
                username,
                token,
                salt,
            } => {
                assert_eq!(username, "me");
                assert_eq!(token, infrasonic_subsonic::token("secret", &salt));
            }
            a => panic!("{a:?}"),
        }
        let k = Profile::new("http://h:4533", "me", "", "KEY", false);
        assert_eq!(k.auth(), Auth::ApiKey { key: "KEY".into() });
    }

    #[test]
    fn only_web_links() {
        assert_eq!(
            web_link(" https://music.example.org/share/x ").as_deref(),
            Some("https://music.example.org/share/x")
        );
        assert!(web_link("http://radio.example.org").is_some());
        for bad in [
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            " javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "httpjavascript:alert(1)",
            "/relative",
            "",
        ] {
            assert_eq!(web_link(bad), None, "{bad}");
        }
    }

    #[test]
    fn activating_moves_a_profile_first() {
        let mut ps = Profiles::default();
        let a = Profile::new("a", "u", "p", "", false);
        let b = Profile::new("b", "u", "p", "", false);
        ps.activate(a.clone());
        ps.activate(b.clone());
        ps.activate(a.clone());
        assert_eq!(ps.list.len(), 2);
        assert_eq!(ps.current().map(|p| p.name.as_str()), Some("a"));
        ps.remove(&a.key());
        assert_eq!(ps.current(), Some(&b));
    }

    #[test]
    fn settings_of_earlier_versions_are_taken_over() {
        let s = Settings::from_json(
            r#"{"theme":"dark","language":"de","backend":"element","max_bit_rate":192,
                "format":"opus","replay_gain":"track","volume":40,"sync_queue":false,
                "scrobble":true,"navigation":{"sections":[{"id":"genres","shown":true}],
                "album_lists":[]}}"#,
        );
        let (p, a) = (&s.shared.playback, &s.shared.appearance);
        assert_eq!((a.theme, a.language), (Theme::Dark, Language::De));
        assert_eq!((p.max_bit_rate, p.format.as_str()), (192, "opus"));
        assert_eq!((p.replay_gain, p.volume), (ReplayGainSetting::Track, 40));
        assert!(!p.sync_queue && p.scrobble);
        assert_eq!(s.backend, "element");
        assert_eq!(a.navigation.sections[0].id, shared::Section::Genres);
        assert_eq!(
            Settings::from_json("{\"theme\":\"light\"}")
                .shared
                .playback
                .volume,
            80
        );
    }

    #[test]
    fn settings_are_kept_in_the_shared_schema() {
        let mut s = Settings::default();
        s.shared.playback.crossfade_secs = 4.0;
        s.shared.appearance.theme = Theme::Black;
        s.equalizer_on = true;
        s.equalizer.gains_db[0] = 6.0;
        let json = serde_json::to_string(&s).expect("json");
        let back = Settings::from_json(&json);
        assert_eq!(back, s);
        let shared: shared::Settings = serde_json::from_str(&json).expect("shared");
        assert_eq!(shared.playback.crossfade_secs, 4.0);
        // Out of range and too long.
        let wild = json.replace("\"crossfade_secs\":4.0", "\"crossfade_secs\":99.0");
        assert_eq!(
            Settings::from_json(&wild).shared.playback.crossfade_secs,
            12.0
        );
        assert_eq!(
            Settings::from_json(&"x".repeat(shared::MAX_BYTES + 1)),
            Settings::default()
        );
    }

    #[test]
    fn visualizer_settings_go_through_the_shared_schema() {
        let mut p = VisPrefs {
            on_start: "visualizer".into(),
            fps: 30,
            scope_view: ScopeView::Xy,
            fall_scheme: SceneScheme::Cover,
            in_cover: true,
            ..VisPrefs::default()
        };
        p.bundle = 3;
        let android = shared::Visualizer {
            hide_bars: false,
            ..shared::Visualizer::default()
        };
        let v = p.into_shared(android);
        assert_eq!(
            (v.on_open, v.fps, v.hide_bars),
            (OnOpen::InCover, 30, false)
        );
        assert_eq!(v.fall_scheme, shared::Scheme::Cover);
        let back = VisPrefs {
            bundle: 3,
            in_cover: true,
            ..VisPrefs::default()
        }
        .with_shared(&v);
        assert_eq!(back, p);
    }
}

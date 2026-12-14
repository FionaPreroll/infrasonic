// SPDX-License-Identifier: GPL-3.0-only
//! Configuration file handling, server profiles and the import of STMPS' `stmp.toml`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use infrasonic_subsonic::Auth;

/// Errors while loading or resolving the configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot write {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid configuration in {path}: {message}")]
    Parse { path: PathBuf, message: String },
    #[error("no server profile configured; create {0} or pass a server URL")]
    NoProfile(PathBuf),
    #[error("unknown profile `{0}`")]
    UnknownProfile(String),
    #[error("profile `{0}` has no URL")]
    MissingUrl(String),
    #[error(
        "no password for profile `{0}`: set `password_command`, store it in the keyring or set INFRASONIC_PASSWORD"
    )]
    MissingPassword(String),
    #[error("password command for profile `{profile}` failed: {message}")]
    PasswordCommand { profile: String, message: String },
}

/// How a profile authenticates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthMethod {
    /// Salted token (default).
    #[default]
    Token,
    /// Legacy hex encoded password (STMPS `plaintext = true`).
    Plain,
    /// OpenSubsonic API key.
    ApiKey,
}

/// One Subsonic server account.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub url: String,
    pub username: String,
    /// Plain text password. Prefer `password_command` or the system keyring.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// Shell command whose first output line is the password, e.g. `pass show music`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    pub auth: AuthMethod,
    /// The SHA-256 of the server's own certificate (self-signed, a home CA), trusted instead of
    /// a certificate authority.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate: Option<String>,
}

pub use crate::settings::{
    Appearance, Offline, Playback, ReplayGainSetting, Troubleshooting, Visualizer,
};

/// Settings only the terminal player has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiConfig {
    /// Frames of the loading spinner.
    pub spinner: String,
    pub cover_art: bool,
    pub mouse: bool,
    /// A built-in theme (`default`, `light`, `mono`) or the name of a file in the `themes`
    /// directory next to the configuration file; unset follows `appearance.theme`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// Colour overrides on top of the theme, e.g. `accent = "#d08770"`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub colors: BTreeMap<String, String>,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            spinner: "▉▊▋▌▍▎▏▎▍▌▋▊▉".into(),
            cover_art: true,
            mouse: true,
            theme: None,
            colors: BTreeMap::new(),
        }
    }
}

/// The folders of the local library (`crate::local`), as paths.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LocalFolders {
    pub folders: Vec<PathBuf>,
    /// Folders inside those that are left out.
    pub excluded: Vec<PathBuf>,
    /// The desktop player plays these folders alone, without a server, though there are profiles.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub without_server: bool,
}

/// The desktop player's preset collections of one's own (VIS-zip): folders with presets and ZIP archives, read where
/// they are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PresetCollections {
    pub own: Vec<PathBuf>,
}

/// The equalizer of the terminal and desktop players (PLAY-eq): whether it is on, the preamp and the gain of each
/// band from 31 Hz to 16 kHz, all in dB, and presets of one's own. The app keeps its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EqualizerConfig {
    pub on: bool,
    pub preamp_db: f32,
    /// Missing bands are flat.
    pub gains_db: Vec<f32>,
    /// One's own presets.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub presets: Vec<EqPreset>,
    /// Kept for each output device: then `devices` holds each one's equalizer by its name, the system's as "".
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub per_device: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub devices: BTreeMap<String, EqualizerConfig>,
    /// The desktop player draws the spectrum of what plays behind the curve.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub spectrum: bool,
}

/// A preset of one's own: a name and the gains of the bands in dB.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EqPreset {
    pub name: String,
    pub gains_db: Vec<f32>,
}

/// Most presets of one's own and output devices kept.
const MAX_EQ_PRESETS: usize = 100;
const MAX_EQ_DEVICES: usize = 32;

impl Default for EqualizerConfig {
    fn default() -> Self {
        Self {
            on: false,
            preamp_db: 0.0,
            gains_db: vec![0.0; crate::comfort::EQ_BANDS],
            presets: Vec::new(),
            per_device: false,
            devices: BTreeMap::new(),
            spectrum: false,
        }
    }
}

impl EqualizerConfig {
    /// What the engine plays: `None` while it is off.
    pub fn engine(&self) -> Option<infrasonic_engine::Equalizer> {
        self.on
            .then(|| infrasonic_engine::Equalizer::new(self.preamp_db, &self.gains_db))
    }

    /// Ten bands, every value in range, and not more presets and devices than are kept.
    pub fn fixed(self) -> Self {
        let e = infrasonic_engine::Equalizer::new(self.preamp_db, &self.gains_db);
        let gains = |g: &[f32]| infrasonic_engine::Equalizer::new(0.0, g).gains_db.to_vec();
        Self {
            preamp_db: e.preamp_db,
            gains_db: e.gains_db.to_vec(),
            presets: self
                .presets
                .into_iter()
                .take(MAX_EQ_PRESETS)
                .map(|p| EqPreset {
                    gains_db: gains(&p.gains_db),
                    ..p
                })
                .collect(),
            devices: self
                .devices
                .into_iter()
                .take(MAX_EQ_DEVICES)
                .map(|(name, d)| {
                    let d = Self {
                        presets: Vec::new(),
                        devices: BTreeMap::new(),
                        ..d
                    };
                    (name, d.fixed())
                })
                .collect(),
            ..self
        }
    }

    /// The equalizer that plays on the output device `device`: its own while they are kept per device.
    pub fn of(&self, device: &str) -> &Self {
        match self.devices.get(device) {
            Some(d) if self.per_device => d,
            _ => self,
        }
    }

    /// The equalizer to change for `device`; kept per device, it starts as the one for all.
    pub fn of_mut(&mut self, device: &str) -> &mut Self {
        if !self.per_device {
            return self;
        }
        if !self.devices.contains_key(device) && self.devices.len() >= MAX_EQ_DEVICES {
            return self;
        }
        let all = Self {
            presets: Vec::new(),
            devices: BTreeMap::new(),
            per_device: false,
            ..self.clone()
        };
        self.devices.entry(device.to_string()).or_insert(all)
    }

    /// Off and flat, without presets of one's own: not worth a section in the file.
    fn is_unused(&self) -> bool {
        *self == Self::default()
    }
}

/// A section left at its defaults is not worth one in the file.
fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// One key or a list of keys in `[keys]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum KeyList {
    One(String),
    Many(Vec<String>),
}

impl KeyList {
    pub fn keys(&self) -> Vec<String> {
        match self {
            Self::One(k) => vec![k.clone()],
            Self::Many(v) => v.clone(),
        }
    }
}

/// The whole configuration file. `playback`, `offline`, `appearance` and `troubleshooting` are the
/// settings all players share (`crate::settings`), `ui` the ones only the terminal player has.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_profile: Option<String>,
    pub profiles: BTreeMap<String, Profile>,
    pub playback: Playback,
    pub offline: Offline,
    pub appearance: Appearance,
    pub ui: UiConfig,
    pub local: LocalFolders,
    #[serde(skip_serializing_if = "EqualizerConfig::is_unused")]
    pub equalizer: EqualizerConfig,
    /// The desktop player's visualizer; the terminal player has none.
    #[serde(skip_serializing_if = "is_default")]
    pub visualizer: Visualizer,
    #[serde(skip_serializing_if = "is_default")]
    pub presets: PresetCollections,
    #[serde(skip_serializing_if = "is_default")]
    pub troubleshooting: Troubleshooting,
    /// Key binding overrides: `"context.action" = ["key", …]`, e.g. `"queue.remove" = "x"`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub keys: BTreeMap<String, KeyList>,
}

/// Moves the keys that have moved since the settings became shared and drops those that are
/// gone. Returns whether it changed any.
fn migrate(table: &mut toml::Table) -> bool {
    // The sections Artists and Folders replaced the choice between tags and folders.
    let dropped = table
        .get_mut("ui")
        .and_then(toml::Value::as_table_mut)
        .and_then(|t| t.remove("browse_mode"))
        .is_some();
    const MOVED: [(&str, &str, &str, &str); 3] = [
        ("playback", "cache_mb", "offline", "cache_mb"),
        ("playback", "save_queue_on_exit", "playback", "sync_queue"),
        ("ui", "language", "appearance", "language"),
    ];
    let mut moved = dropped;
    for (from, key, to, new_key) in MOVED {
        let Some(value) = table
            .get_mut(from)
            .and_then(toml::Value::as_table_mut)
            .and_then(|t| t.remove(key))
        else {
            continue;
        };
        moved = true;
        if let toml::Value::Table(t) = table.entry(to).or_insert_with(|| toml::Table::new().into())
        {
            t.entry(new_key).or_insert(value);
        }
    }
    moved
}

/// Locations of infrasonic's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub config_file: PathBuf,
    pub cache_dir: PathBuf,
    /// Pinned songs and other data that must not be wiped like a cache.
    pub data_dir: PathBuf,
    pub log_file: PathBuf,
}

impl Paths {
    /// Platform defaults: XDG directories on Linux and macOS, `%APPDATA%` on Windows.
    pub fn platform() -> Self {
        let (config, cache, data, state) = match etcetera::choose_base_strategy() {
            Ok(b) => {
                use etcetera::BaseStrategy;
                let state = b.state_dir().unwrap_or_else(|| b.data_dir());
                (b.config_dir(), b.cache_dir(), b.data_dir(), state)
            }
            Err(_) => {
                let here = PathBuf::from(".");
                (here.clone(), here.clone(), here.clone(), here)
            }
        };
        Self {
            config_file: config.join("infrasonic").join("config.toml"),
            cache_dir: cache.join("infrasonic"),
            data_dir: data.join("infrasonic"),
            log_file: state.join("infrasonic").join("infrasonic.log"),
        }
    }

    /// Where STMPS looked for its configuration.
    pub fn stmps_candidates() -> Vec<PathBuf> {
        let mut v = Vec::new();
        if let Ok(b) = etcetera::choose_base_strategy() {
            use etcetera::BaseStrategy;
            v.push(b.config_dir().join("stmp").join("stmp.toml"));
            v.push(b.home_dir().join(".config").join("stmp").join("stmp.toml"));
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            v.push(dir.join("stmp.toml"));
        }
        v.dedup();
        v
    }
}

impl Config {
    /// Parse TOML text. Files from before the shared settings still load.
    pub fn parse(text: &str, origin: &Path) -> Result<Self, ConfigError> {
        let err = |e: toml::de::Error| ConfigError::Parse {
            path: origin.to_path_buf(),
            message: e.to_string(),
        };
        let mut table: toml::Table = toml::from_str(text).map_err(err)?;
        // Parsing the text itself keeps the line numbers in error messages.
        let config: Self = if migrate(&mut table) {
            toml::Value::Table(table).try_into().map_err(err)?
        } else {
            toml::from_str(text).map_err(err)?
        };
        Ok(Self {
            playback: config.playback.fixed(),
            offline: config.offline.fixed(),
            equalizer: config.equalizer.fixed(),
            visualizer: config.visualizer.fixed(),
            ..config
        })
    }

    /// The terminal theme: `ui.theme`, else the built-in one for `appearance.theme`.
    pub fn theme(&self) -> &str {
        match (&self.ui.theme, self.appearance.theme) {
            (Some(t), _) => t,
            (None, crate::settings::Theme::Light) => "light",
            (None, _) => "default",
        }
    }

    /// Load from a file. A missing file yields the default configuration.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(t) => Self::parse(&t, path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(ConfigError::Read {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    /// Serialize to TOML.
    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_default()
    }

    /// Write to a file, creating parent directories. On Unix the file is only readable by the
    /// owner because it may contain credentials.
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let err = |source| ConfigError::Write {
            path: path.to_path_buf(),
            source,
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(err)?;
        }
        // Private before the credentials go in: a new file is created as 0600, an existing one
        // (e.g. a symlink into dotfiles, which stays one) is restricted first.
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            open.mode(0o600);
            if path.exists() {
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                    .map_err(err)?;
            }
        }
        let mut f = open.open(path).map_err(err)?;
        std::io::Write::write_all(&mut f, self.to_toml().as_bytes()).map_err(err)?;
        Ok(())
    }

    /// Convert an STMPS `stmp.toml` into a configuration with one profile named `stmps`.
    pub fn from_stmps(text: &str, origin: &Path) -> Result<Self, ConfigError> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Stmp {
            auth: StmpAuth,
            server: StmpServer,
            client: StmpClient,
            ui: StmpUi,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct StmpAuth {
            username: String,
            password: Option<String>,
            plaintext: bool,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct StmpServer {
            host: String,
            scrobble: bool,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct StmpClient {
            #[serde(rename = "random-songs")]
            random_songs: Option<u32>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct StmpUi {
            spinner: Option<String>,
        }
        let s: Stmp = toml::from_str(text).map_err(|e| ConfigError::Parse {
            path: origin.to_path_buf(),
            message: e.to_string(),
        })?;
        let mut c = Config::default();
        c.profiles.insert(
            "stmps".into(),
            Profile {
                url: s.server.host,
                username: s.auth.username,
                password: s.auth.password,
                auth: if s.auth.plaintext {
                    AuthMethod::Plain
                } else {
                    AuthMethod::Token
                },
                ..Profile::default()
            },
        );
        c.default_profile = Some("stmps".into());
        c.playback.scrobble = s.server.scrobble;
        if let Some(n) = s.client.random_songs {
            c.playback.random_songs = n;
        }
        if let Some(sp) = s.ui.spinner.filter(|s| !s.is_empty()) {
            c.ui.spinner = sp;
        }
        Ok(c)
    }

    /// Pick a profile: the named one, else `default_profile`, else the only one.
    pub fn profile(&self, name: Option<&str>) -> Result<(String, Profile), ConfigError> {
        let name = match name.or(self.default_profile.as_deref()) {
            Some(n) => n.to_string(),
            None if self.profiles.len() == 1 => {
                self.profiles.keys().next().cloned().unwrap_or_default()
            }
            None => return Err(ConfigError::NoProfile(PathBuf::new())),
        };
        self.profiles
            .get(&name)
            .cloned()
            .map(|p| (name.clone(), p))
            .ok_or(ConfigError::UnknownProfile(name))
    }
}

/// Build a profile from a URL like `https://user:pass@host:port/path` (STMPS CLI syntax).
pub fn profile_from_url(url: &str) -> Result<Profile, ConfigError> {
    let mut u = url::Url::parse(url).map_err(|e| ConfigError::Parse {
        path: PathBuf::from("<command line>"),
        message: format!("invalid server URL `{url}`: {e}"),
    })?;
    let username = percent_decode(u.username());
    let password = u.password().map(percent_decode);
    let _ = u.set_username("");
    let _ = u.set_password(None);
    Ok(Profile {
        url: u.to_string().trim_end_matches('/').to_string(),
        username,
        password,
        ..Profile::default()
    })
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={s}").as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_else(|| s.to_string())
}

/// Keyring service name used for passwords.
pub const KEYRING_SERVICE: &str = "infrasonic";

/// Keyring user name for a profile: `username@url`.
pub fn keyring_user(profile: &Profile) -> String {
    format!("{}@{}", profile.username, profile.url)
}

/// Store a password in the system keyring.
#[cfg(feature = "keyring")]
pub fn store_password(profile: &Profile, password: &str) -> Result<(), String> {
    keyring::Entry::new(KEYRING_SERVICE, &keyring_user(profile))
        .and_then(|e| e.set_password(password))
        .map_err(|e| e.to_string())
}

fn keyring_password(profile: &Profile) -> Option<String> {
    #[cfg(feature = "keyring")]
    {
        keyring::Entry::new(KEYRING_SERVICE, &keyring_user(profile))
            .and_then(|e| e.get_password())
            .ok()
    }
    #[cfg(not(feature = "keyring"))]
    {
        let _ = profile;
        None
    }
}

fn run_password_command(name: &str, cmd: &str) -> Result<String, ConfigError> {
    let fail = |message: String| ConfigError::PasswordCommand {
        profile: name.to_string(),
        message,
    };
    #[cfg(windows)]
    let out = std::process::Command::new("cmd").args(["/C", cmd]).output();
    #[cfg(not(windows))]
    let out = std::process::Command::new("sh").args(["-c", cmd]).output();
    let out = out.map_err(|e| fail(e.to_string()))?;
    if !out.status.success() {
        return Err(fail(format!(
            "exit status {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text.lines().next().unwrap_or("").to_string())
}

/// The client of a profile, trusting its own certificate where it has one.
pub fn client(name: &str, p: &Profile) -> Result<infrasonic_subsonic::Client, crate::CoreError> {
    let mut b = infrasonic_subsonic::Client::builder(&p.url, resolve_auth(name, p)?)
        .client_name("infrasonic");
    if let Some(pin) = &p.certificate {
        b = b.trust_own_certificate(Some(pin));
    }
    Ok(b.build()?)
}

/// Resolve the credentials of a profile. Order: API key, `password_command`,
/// `INFRASONIC_PASSWORD`, keyring, `password` in the file.
pub fn resolve_auth(name: &str, p: &Profile) -> Result<Auth, ConfigError> {
    if p.url.trim().is_empty() {
        return Err(ConfigError::MissingUrl(name.into()));
    }
    if p.auth == AuthMethod::ApiKey || (p.username.is_empty() && p.api_key.is_some()) {
        let key = p
            .api_key
            .clone()
            .or_else(|| std::env::var("INFRASONIC_API_KEY").ok())
            .ok_or_else(|| ConfigError::MissingPassword(name.into()))?;
        return Ok(Auth::ApiKey { key });
    }
    let password = if let Some(cmd) = &p.password_command {
        run_password_command(name, cmd)?
    } else if let Ok(pw) = std::env::var("INFRASONIC_PASSWORD") {
        pw
    } else if let Some(pw) = keyring_password(p) {
        pw
    } else if let Some(pw) = &p.password {
        pw.clone()
    } else {
        return Err(ConfigError::MissingPassword(name.into()));
    };
    let username = p.username.clone();
    Ok(match p.auth {
        AuthMethod::Plain => Auth::Plain { username, password },
        _ => Auth::Token { username, password },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Language;

    /// docs/CONFIG.md names every key the file may hold.
    #[test]
    fn every_key_is_in_the_documentation() {
        fn walk(table: &toml::Table, keys: &mut Vec<String>) {
            for (k, v) in table {
                match (k.as_str(), v) {
                    // Tables of names: the profiles' keys count, a binding's, a colour's or a device's not.
                    ("profiles", toml::Value::Table(t)) => t
                        .values()
                        .filter_map(toml::Value::as_table)
                        .for_each(|t| walk(t, keys)),
                    ("keys" | "colors" | "navigation", _) => keys.push(k.clone()),
                    ("devices", _) => {}
                    (_, toml::Value::Table(t)) => walk(t, keys),
                    (_, v) => {
                        keys.push(k.clone());
                        for t in v
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(toml::Value::as_table)
                        {
                            walk(t, keys);
                        }
                    }
                }
            }
        }
        let doc = include_str!("../../../docs/CONFIG.md");
        // Every value that is left out of the file while unset or default, set.
        let mut c = Config {
            default_profile: Some("home".into()),
            ..Config::default()
        };
        let set = Some(String::from("x"));
        c.profiles.insert(
            "home".into(),
            Profile {
                password: set.clone(),
                password_command: set.clone(),
                api_key: set.clone(),
                certificate: set.clone(),
                ..Profile::default()
            },
        );
        c.playback.mobile_bit_rate = Some(128);
        c.playback.device = set.clone();
        c.offline.download_bit_rate = Some(128);
        c.appearance
            .navigation
            .set_shown(crate::settings::Section::Radio, false);
        c.ui.theme = set;
        c.ui.colors.insert("accent".into(), "red".into());
        c.local.without_server = true;
        c.equalizer.on = true;
        c.equalizer.per_device = true;
        c.equalizer.spectrum = true;
        c.equalizer.presets.push(EqPreset {
            name: "x".into(),
            gains_db: vec![0.0],
        });
        c.visualizer.seconds = 1;
        c.presets.own.push("x".into());
        c.troubleshooting.anonymize_file_names = true;
        c.keys
            .insert("queue.remove".into(), KeyList::One("x".into()));

        let mut keys = Vec::new();
        walk(&toml::from_str(&c.to_toml()).unwrap(), &mut keys);
        let missing: Vec<_> = keys
            .iter()
            .filter(|k| {
                ![format!("`{k}`"), format!("[{k}]"), format!(".{k}]")]
                    .iter()
                    .any(|p| doc.contains(p.as_str()))
            })
            .collect();
        assert!(missing.is_empty(), "docs/CONFIG.md misses {missing:?}");
    }

    #[test]
    fn default_config_roundtrips() {
        let mut c = Config::default();
        c.profiles.insert(
            "home".into(),
            Profile {
                url: "https://music.example.com".into(),
                username: "me".into(),
                password_command: Some("pass show music".into()),
                ..Profile::default()
            },
        );
        let text = c.to_toml();
        let back = Config::parse(&text, Path::new("x")).expect("parse");
        assert_eq!(back, c);
    }

    #[test]
    fn keeps_local_folders_and_navigation() {
        let mut c = Config::default();
        c.local.folders.push(PathBuf::from("/music"));
        c.local.excluded.push(PathBuf::from("/music/podcasts"));
        let nav = &mut c.appearance.navigation;
        nav.set_shown(crate::settings::Section::Genres, false);
        nav.move_section(crate::settings::Section::Local, 0);
        let back = Config::parse(&c.to_toml(), Path::new("x")).expect("roundtrip");
        assert_eq!(back, c);
    }

    #[test]
    fn parses_keys_themes_and_playback_options() {
        let text = r##"
[playback]
replay_gain = "album"
replay_gain_preamp = -2.5

[offline]
cache_mb = 0

[appearance]
language = "de"

[ui]
theme = "nord"

[ui.colors]
accent = "#88c0d0"

[keys]
"queue.remove" = ["x", "Del"]
"global.toggle_pause" = "Ctrl-t"
"##;
        let c = Config::parse(text, Path::new("cfg")).expect("parse");
        assert_eq!(c.playback.replay_gain, ReplayGainSetting::Album);
        assert_eq!(c.offline.cache_mb, 0);
        assert_eq!(c.appearance.language, Language::De);
        assert_eq!(c.theme(), "nord");
        assert_eq!(c.ui.colors["accent"], "#88c0d0");
        assert_eq!(c.keys["queue.remove"].keys(), ["x", "Del"]);
        assert_eq!(c.keys["global.toggle_pause"].keys(), ["Ctrl-t"]);
        let back = Config::parse(&c.to_toml(), Path::new("x")).expect("roundtrip");
        assert_eq!(back, c);
    }

    #[test]
    fn files_from_before_the_shared_settings_load() {
        let text = "[playback]\ncache_mb = 0\nsave_queue_on_exit = false\nvolume = 200\n\n\
                    [ui]\nlanguage = \"de\"\nbrowse_mode = \"tags\"\n";
        let c = Config::parse(text, Path::new("cfg")).expect("parse");
        assert_eq!(c.offline.cache_mb, 0);
        assert!(!c.playback.sync_queue);
        assert_eq!(c.playback.volume, 100);
        assert_eq!(c.appearance.language, Language::De);
        assert_eq!(c.theme(), "default");
        let c =
            Config::parse("[appearance]\ntheme = \"light\"\n", Path::new("cfg")).expect("light");
        assert_eq!(c.theme(), "light");
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let e = Config::parse("[ui]\nmousee = true\n", Path::new("cfg")).expect_err("typo");
        assert!(e.to_string().contains("mousee"), "{e}");
        assert!(e.to_string().contains("line 2"), "{e}");
    }

    #[test]
    fn imports_stmps_config() {
        let text = r#"
[auth]
username = 'admin'
password = 'password'
plaintext = true

[server]
host = 'https://your-subsonic-host.tld'
scrobble = true

[client]
random-songs = 25

[ui]
spinner = '|/-\'
"#;
        let c = Config::from_stmps(text, Path::new("stmp.toml")).expect("import");
        let (name, p) = c.profile(None).expect("profile");
        assert_eq!(name, "stmps");
        assert_eq!(p.url, "https://your-subsonic-host.tld");
        assert_eq!(p.auth, AuthMethod::Plain);
        assert_eq!(p.password.as_deref(), Some("password"));
        assert!(c.playback.scrobble);
        assert_eq!(c.playback.random_songs, 25);
        assert_eq!(c.ui.spinner, "|/-\\");
    }

    #[test]
    fn profile_selection() {
        let mut c = Config::default();
        assert!(matches!(c.profile(None), Err(ConfigError::NoProfile(_))));
        c.profiles.insert("a".into(), Profile::default());
        assert_eq!(c.profile(None).expect("only one").0, "a");
        c.profiles.insert("b".into(), Profile::default());
        assert!(c.profile(None).is_err());
        c.default_profile = Some("b".into());
        assert_eq!(c.profile(None).expect("default").0, "b");
        assert!(matches!(
            c.profile(Some("zzz")),
            Err(ConfigError::UnknownProfile(_))
        ));
    }

    #[test]
    fn url_with_credentials() {
        let p = profile_from_url("https://al%40ice:p%3Ass@host:4533/music").expect("url");
        assert_eq!(p.username, "al@ice");
        assert_eq!(p.password.as_deref(), Some("p:ss"));
        assert_eq!(p.url, "https://host:4533/music");
    }

    #[test]
    fn password_command_and_api_key() {
        let p = Profile {
            url: "http://x".into(),
            username: "u".into(),
            password_command: Some("echo secret; echo ignored".into()),
            ..Profile::default()
        };
        #[cfg(not(windows))]
        assert_eq!(
            resolve_auth("p", &p).expect("auth"),
            Auth::Token {
                username: "u".into(),
                password: "secret".into()
            }
        );
        let k = Profile {
            url: "http://x".into(),
            api_key: Some("k".into()),
            auth: AuthMethod::ApiKey,
            ..Profile::default()
        };
        assert_eq!(
            resolve_auth("k", &k).expect("auth"),
            Auth::ApiKey { key: "k".into() }
        );
        let missing = Profile {
            url: String::new(),
            ..Profile::default()
        };
        assert!(matches!(
            resolve_auth("m", &missing),
            Err(ConfigError::MissingUrl(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn saved_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tmp");
        let path = dir.path().join("sub/config.toml");
        Config::default().save(&path).expect("save");
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(Config::load(&path).expect("load"), Config::default());
        // An older file that others could read becomes private too.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        Config::default().save(&path).expect("save again");
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn equalizer_in_range_and_only_when_used() {
        let c = Config::parse(
            "[equalizer]\non = true\npreamp_db = -30.0\ngains_db = [3.0, 99.0]\n",
            Path::new("t"),
        )
        .expect("parse");
        let e = &c.equalizer;
        assert_eq!(e.preamp_db, -12.0);
        assert_eq!(e.gains_db[..3], [3.0, 12.0, 0.0]);
        assert_eq!(e.gains_db.len(), 10);
        assert!(c.to_toml().contains("[equalizer]"));
        assert!(!Config::default().to_toml().contains("equalizer"));
    }

    #[test]
    fn equalizer_per_device_and_own_presets() {
        let mut c = Config::default();
        c.equalizer.presets.push(EqPreset {
            name: "Evening".into(),
            gains_db: vec![4.0, 99.0],
        });
        c.equalizer.on = true;
        c.equalizer.per_device = true;
        c.equalizer.of_mut("USB Audio").gains_db[0] = 6.0;
        assert_eq!(c.equalizer.of("USB Audio").gains_db[0], 6.0);
        assert!(c.equalizer.of("USB Audio").on, "starts as the one for all");
        assert_eq!(c.equalizer.of("").gains_db[0], 0.0);
        let again = Config::parse(&c.to_toml(), Path::new("t")).expect("parse");
        assert_eq!(again.equalizer.presets[0].gains_db[..2], [4.0, 12.0]);
        assert_eq!(again.equalizer.of("USB Audio").gains_db[0], 6.0);
        c.equalizer.per_device = false;
        assert_eq!(c.equalizer.of("USB Audio").gains_db[0], 0.0);
    }

    #[test]
    fn visualizer_in_range_and_only_when_changed() {
        let c = Config::parse(
            "[visualizer]\nfall_seconds = 500\nscope_view = \"xy\"\n",
            Path::new("t"),
        )
        .expect("parse");
        assert_eq!(c.visualizer.fall_seconds, 60);
        assert_eq!(c.visualizer.scope_view, crate::settings::ScopeView::Xy);
        assert!(c.to_toml().contains("[visualizer]"));
        assert!(!Config::default().to_toml().contains("visualizer"));
    }

    #[test]
    fn own_preset_collections_are_kept_only_when_there_are_some() {
        let mut c = Config::default();
        assert!(!c.to_toml().contains("presets"));
        c.presets.own = vec![PathBuf::from("/m/Presets"), PathBuf::from("/m/new.zip")];
        let back = Config::parse(&c.to_toml(), Path::new("t")).expect("parse");
        assert_eq!(back.presets, c.presets);
    }
}

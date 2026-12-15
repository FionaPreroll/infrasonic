// SPDX-License-Identifier: GPL-3.0-only
//! The app's settings and servers as the `config.toml` of the desktop and terminal players, to move to them.

use std::collections::BTreeMap;

use infrasonic_core::config::{AuthMethod, Config, EqualizerConfig, Profile};
use infrasonic_core::settings::Settings;

use crate::app::Infrasonic;
use crate::types::{EqualizerSettings, ServerAuth, ServerProfile};

#[uniffi::export]
impl Infrasonic {
    /// The settings, the servers and the equalizer as a `config.toml` for the desktop and terminal players. A
    /// password the app keeps (plain login) and API keys go in only `with_secrets`; a server with token login
    /// keeps no password, so those players ask for it.
    pub fn export_config(&self, with_secrets: bool) -> String {
        let profiles = self.profiles();
        let active = self.active_profile_id();
        config(
            &profiles,
            active.as_deref(),
            self.settings(),
            self.equalizer(),
            with_secrets,
        )
        .to_toml()
    }
}

/// The `config.toml` the export writes.
fn config(
    profiles: &[ServerProfile],
    active: Option<&str>,
    settings: Settings,
    equalizer: Option<EqualizerSettings>,
    with_secrets: bool,
) -> Config {
    let mut config = Config::default();
    let mut names: BTreeMap<String, Profile> = BTreeMap::new();
    for p in profiles {
        let name = unique(&names, if p.name.is_empty() { &p.url } else { &p.name });
        if active == Some(p.id.as_str()) {
            config.default_profile = Some(name.clone());
        }
        names.insert(name, profile(p, with_secrets));
    }
    config.profiles = names;
    let Settings {
        playback,
        appearance,
        offline,
        visualizer,
        troubleshooting,
        ..
    } = settings.fixed();
    config.playback = playback;
    config.appearance = appearance;
    config.offline = offline;
    config.visualizer = visualizer;
    config.troubleshooting = troubleshooting;
    if let Some(eq) = equalizer {
        config.equalizer = EqualizerConfig {
            on: true,
            preamp_db: eq.preamp_db,
            gains_db: eq.gains_db,
            ..EqualizerConfig::default()
        };
    }
    config
}

fn profile(p: &ServerProfile, with_secrets: bool) -> Profile {
    let (auth, password, api_key) = match &p.auth {
        ServerAuth::Token { .. } => (AuthMethod::Token, None, None),
        ServerAuth::Plain { password, .. } => (AuthMethod::Plain, Some(password.clone()), None),
        ServerAuth::ApiKey { key } => (AuthMethod::ApiKey, None, Some(key.clone())),
    };
    Profile {
        url: p.url.clone(),
        username: p.auth.username().to_owned(),
        password: password.filter(|_| with_secrets),
        api_key: api_key.filter(|_| with_secrets),
        auth,
        certificate: p.pinned_certificate.clone().filter(|_| p.allow_self_signed),
        ..Profile::default()
    }
}

/// `name`, or with a number after it where a server of that name is already there.
fn unique(names: &BTreeMap<String, Profile>, name: &str) -> String {
    (1..)
        .map(|n| {
            if n == 1 {
                name.to_owned()
            } else {
                format!("{name} ({n})")
            }
        })
        .find(|n| !names.contains_key(n))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn server(id: &str, name: &str, auth: ServerAuth) -> ServerProfile {
        ServerProfile {
            id: id.into(),
            name: name.into(),
            url: format!("https://{id}.example"),
            auth,
            allow_self_signed: id == "b",
            pinned_certificate: Some("ab12".into()),
        }
    }

    fn servers() -> Vec<ServerProfile> {
        vec![
            server(
                "a",
                "Home",
                ServerAuth::Token {
                    username: "fiona".into(),
                    token: "t".into(),
                    salt: "s".into(),
                },
            ),
            server(
                "b",
                "Home",
                ServerAuth::Plain {
                    username: "fiona".into(),
                    password: "secret".into(),
                },
            ),
            server("c", "", ServerAuth::ApiKey { key: "key".into() }),
        ]
    }

    #[test]
    fn servers_and_settings_become_a_config_the_players_read() {
        let mut settings = Settings::default();
        settings.offline.cache_mb = 4096;
        settings.playback.crossfade_secs = 3.0;
        let eq = EqualizerSettings {
            preamp_db: -2.0,
            gains_db: vec![1.0; 10],
        };
        let text = config(&servers(), Some("b"), settings, Some(eq), false).to_toml();
        let c = Config::parse(&text, Path::new("config.toml")).expect("a config the players read");
        assert_eq!(c.default_profile.as_deref(), Some("Home (2)"));
        let names: Vec<_> = c.profiles.keys().map(String::as_str).collect();
        assert_eq!(names, ["Home", "Home (2)", "https://c.example"]);
        let home = &c.profiles["Home"];
        assert_eq!(
            (home.username.as_str(), home.auth),
            ("fiona", AuthMethod::Token)
        );
        assert_eq!(home.certificate, None, "trusted only with self-signed on");
        assert_eq!(c.profiles["Home (2)"].certificate.as_deref(), Some("ab12"));
        assert_eq!(c.profiles["https://c.example"].auth, AuthMethod::ApiKey);
        assert!(!text.contains("secret") && !text.contains("\"key\""));
        assert_eq!((c.offline.cache_mb, c.playback.crossfade_secs), (4096, 3.0));
        assert!(c.equalizer.on && c.equalizer.preamp_db == -2.0);
    }

    #[test]
    fn secrets_only_when_asked() {
        let text = config(&servers(), None, Settings::default(), None, true).to_toml();
        let c = Config::parse(&text, Path::new("config.toml")).expect("config");
        assert_eq!(c.default_profile, None);
        assert_eq!(
            c.profiles["Home"].password, None,
            "a token keeps no password"
        );
        assert_eq!(c.profiles["Home (2)"].password.as_deref(), Some("secret"));
        assert_eq!(
            c.profiles["https://c.example"].api_key.as_deref(),
            Some("key")
        );
        assert!(!c.equalizer.on);
    }
}

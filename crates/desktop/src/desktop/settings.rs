// SPDX-License-Identifier: GPL-3.0-only
//! The settings (SET-*): what the menus show as chosen, the search over the settings, and each choice saved to the
//! configuration and applied to the session at once. They have no state of their own: what they show is the
//! configuration's. The groups of other areas (servers, local music, offline, keys, the sidebar) keep their code in
//! the area's module.

use std::cell::RefCell;
use std::rc::Weak;

use infrasonic_core::engine::Command;
use infrasonic_core::settings::choices::{
    BIT_RATES, CROSSFADE_SECS, FORMATS, GAIN_STEP_DB, RESUME_MINUTES, SEEK_STEPS,
};
use infrasonic_core::settings::{GAIN_DB, Language, ReplayGainSetting};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::{Desktop, with};
use crate::about;
use crate::ui::{App, Group, Player, SettingHit, SettingIndex, Settings, Theme};

/// The Settings page's callbacks, those of the sidebar's and offline's groups among them; the groups of servers and
/// local music wire their own.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let settings = app.global::<Settings>();
    let w = on();
    settings.on_set_theme(move |t| with(&w, move |d| d.set_theme(t)));
    let w = on();
    settings.on_search(move |q| with(&w, move |d| d.search_settings(&q)));
    let w = on();
    settings.on_nav_shown(move |i, on| with(&w, move |d| d.nav_shown(i as usize, on)));
    let w = on();
    settings.on_nav_move(move |i, by| with(&w, move |d| d.nav_move(i as usize, by)));
    let w = on();
    settings.on_list_shown(move |i, on| with(&w, move |d| d.list_shown(i as usize, on)));
    let w = on();
    settings.on_list_move(move |i, by| with(&w, move |d| d.list_move(i as usize, by)));
    let w = on();
    settings.on_set_language(move |i| with(&w, move |d| d.set_language(i)));
    let w = on();
    settings.on_set_replay_gain(move |i| with(&w, move |d| d.set_replay_gain(i)));
    let w = on();
    settings.on_set_crossfade(move |i| with(&w, move |d| d.set_crossfade(i as usize)));
    let w = on();
    settings.on_set_seek_step(move |i| with(&w, move |d| d.set_seek_step(i as usize)));
    let w = on();
    settings.on_set_bit_rate(move |i| with(&w, move |d| d.set_bit_rate(i as usize)));
    let w = on();
    settings.on_set_format(move |i| with(&w, move |d| d.set_format(i as usize)));
    let w = on();
    settings.on_step_preamp(move |by| with(&w, move |d| d.step_preamp(by)));
    let w = on();
    settings.on_step_fallback(move |by| with(&w, move |d| d.step_fallback(by)));
    let w = on();
    settings.on_set_prevent_clipping(move |on| with(&w, move |d| d.set_prevent_clipping(on)));
    let w = on();
    settings.on_set_resume(move |i| with(&w, move |d| d.set_resume(i as usize)));
    let w = on();
    settings.on_set_device(move |i| with(&w, move |d| d.set_device(i as usize)));
    let w = on();
    settings.on_set_auto_favorites(move |on| with(&w, move |d| d.set_auto_favorites(on)));
    let w = on();
    settings.on_set_keep_quality(move |i| with(&w, move |d| d.set_keep_quality(i as usize)));
    let w = on();
    settings.on_set_preload(move |i| with(&w, move |d| d.set_preload(i as usize)));
    let w = on();
    settings.on_set_cache(move |i| with(&w, move |d| d.set_cache_size(i as usize)));
    let w = on();
    settings.on_clear_cache(move || with(&w, |d| d.clear_cache()));
    let w = on();
    settings.on_unkeep_all(move || with(&w, |d| d.ask_unkeep_all()));
    let w = on();
    settings.on_set_sync_queue(move |on| with(&w, move |d| d.set_sync_queue(on)));
    let w = on();
    settings.on_set_scrobble(move |on| with(&w, move |d| d.set_scrobble(on)));
    let w = on();
    settings.on_set_anonymize(move |on| with(&w, move |d| d.set_anonymize(on)));
}

impl Desktop {
    pub(super) fn show_settings(&self, app: &App) {
        let s = app.global::<Settings>();
        let c = &self.config;
        self.show_menus(&s);
        s.set_preamp(gain(c.playback.replay_gain_preamp).into());
        s.set_fallback(gain(c.playback.replay_gain_fallback).into());
        s.set_prevent_clipping(c.playback.prevent_clipping);
        self.show_devices(app);
        self.show_folder_settings(&s);
        s.set_songs(self.library.len() as i32);
        s.set_version(about::VERSION.into());
        s.set_build(about::BUILD.unwrap_or("–").into());
        s.set_commit(about::COMMIT.map_or("–", |c| &c[..c.len().min(7)]).into());
        s.set_date(about::DATE.unwrap_or("–").into());
        s.set_updates(about::build().is_some());
        let player = app.global::<Player>();
        player.set_volume(f32::from(c.playback.volume) / 100.0);
        player.set_seek_step(c.playback.seek_step as i32);
        self.show_servers(app);
        self.show_keys();
    }

    /// What the settings' menus show as chosen. A menu shows only what it is given, so each setter
    /// calls this after saving, or the menu keeps showing the choice before.
    fn show_menus(&self, s: &Settings) {
        let c = &self.config;
        s.set_theme(match c.appearance.theme {
            infrasonic_core::settings::Theme::Light => Theme::Light,
            infrasonic_core::settings::Theme::Dark => Theme::Dark,
            infrasonic_core::settings::Theme::Black => Theme::Black,
            infrasonic_core::settings::Theme::System => Theme::System,
        });
        s.set_language(match c.appearance.language {
            Language::Auto => 0,
            Language::En => 1,
            Language::De => 2,
        });
        s.set_replay_gain(match c.playback.replay_gain {
            ReplayGainSetting::Off => 0,
            ReplayGainSetting::Track => 1,
            ReplayGainSetting::Album => 2,
            ReplayGainSetting::Auto => 3,
        });
        s.set_crossfade(crossfade_index(c.playback.crossfade_secs) as i32);
        s.set_seek_step(nearest(&SEEK_STEPS, c.playback.seek_step) as i32);
        let p = &c.playback;
        s.set_bit_rate(nearest(&BIT_RATES, p.max_bit_rate) as i32);
        s.set_format(
            FORMATS
                .iter()
                .position(|f| *f == p.format)
                .unwrap_or(FORMATS.len() - 1) as i32,
        );
        s.set_resume(nearest(&RESUME_MINUTES, p.resume_after_minutes) as i32);
        self.show_offline_settings(s);
    }

    /// Save the settings and apply them to the session, at once.
    pub(super) fn save(&self) {
        if let Err(e) = self.config.save(&self.config_path) {
            tracing::warn!("cannot save the settings: {e}");
        }
        self.session
            .apply(&self.config.playback, &self.config.offline);
    }

    /// Save a choice made in a menu and show it as chosen.
    pub(super) fn chosen(&self) {
        self.save();
        if let Some(app) = self.ui() {
            self.show_menus(&app.global::<Settings>());
        }
    }

    /// The settings whose names hold `query` (SET-search), ignoring case and accents; the offline group's only
    /// with a server, which it belongs to.
    pub fn search_settings(&self, query: &str) {
        let Some(app) = self.ui() else { return };
        let q = infrasonic_library::text::sort_key(query.trim());
        let hits: Vec<SettingHit> = if q.is_empty() {
            Vec::new()
        } else {
            app.global::<SettingIndex>()
                .get_all()
                .iter()
                .filter(|h| self.server.is_some() || h.group != Group::Offline)
                .filter(|h| cfg!(target_os = "macos") || !h.mac)
                .filter(|h| infrasonic_library::text::sort_key(&h.name).contains(&q))
                .collect()
        };
        app.global::<Settings>()
            .set_hits(ModelRc::new(VecModel::from(hits)));
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.config.appearance.theme = match theme {
            Theme::Light => infrasonic_core::settings::Theme::Light,
            Theme::Dark => infrasonic_core::settings::Theme::Dark,
            Theme::Black => infrasonic_core::settings::Theme::Black,
            Theme::System => infrasonic_core::settings::Theme::System,
        };
        self.save();
        if let Some(app) = self.ui() {
            app.global::<Settings>().set_theme(theme);
        }
    }

    pub fn set_language(&mut self, i: i32) {
        self.config.appearance.language = match i {
            1 => Language::En,
            2 => Language::De,
            _ => Language::Auto,
        };
        self.chosen();
        select_language(self.config.appearance.language);
        self.show_keys();
    }

    pub fn set_replay_gain(&mut self, i: i32) {
        self.config.playback.replay_gain = match i {
            1 => ReplayGainSetting::Track,
            2 => ReplayGainSetting::Album,
            3 => ReplayGainSetting::Auto,
            _ => ReplayGainSetting::Off,
        };
        self.chosen();
    }

    pub fn set_seek_step(&mut self, i: usize) {
        self.config.playback.seek_step = SEEK_STEPS.get(i).copied().unwrap_or(10);
        self.chosen();
        if let Some(app) = self.ui() {
            app.global::<Player>()
                .set_seek_step(self.config.playback.seek_step as i32);
        }
    }

    pub fn set_crossfade(&mut self, i: usize) {
        self.config.playback.crossfade_secs = CROSSFADE_SECS.get(i).copied().unwrap_or(0.0);
        self.chosen();
    }

    pub fn set_bit_rate(&mut self, i: usize) {
        self.config.playback.max_bit_rate = BIT_RATES.get(i).copied().unwrap_or(0);
        self.chosen();
    }

    pub fn set_format(&mut self, i: usize) {
        self.config.playback.format = FORMATS.get(i).copied().unwrap_or_default().into();
        self.chosen();
    }

    /// Raise (`by` > 0) or lower the ReplayGain preamp by half a dB a step.
    pub fn step_preamp(&mut self, by: i32) {
        let p = &mut self.config.playback;
        p.replay_gain_preamp = step_gain(p.replay_gain_preamp, by);
        self.replay_gain_changed();
    }

    /// Raise or lower the gain of songs without ReplayGain.
    pub fn step_fallback(&mut self, by: i32) {
        let p = &mut self.config.playback;
        p.replay_gain_fallback = step_gain(p.replay_gain_fallback, by);
        self.replay_gain_changed();
    }

    pub fn set_prevent_clipping(&mut self, on: bool) {
        self.config.playback.prevent_clipping = on;
        self.replay_gain_changed();
    }

    fn replay_gain_changed(&mut self) {
        self.save();
        if let Some(app) = self.ui() {
            self.show_settings(&app);
        }
    }

    pub fn set_resume(&mut self, i: usize) {
        self.config.playback.resume_after_minutes = RESUME_MINUTES.get(i).copied().unwrap_or(0);
        self.chosen();
    }

    /// The devices to choose from: the system's, those it has, and the one chosen though it is away.
    fn device_names(&self) -> Vec<String> {
        let mut names = vec![String::new()];
        names.extend(self.devices.iter().cloned());
        if let Some(d) = &self.config.playback.device
            && !names.contains(d)
        {
            names.push(d.clone());
        }
        names
    }

    pub(super) fn show_devices(&self, app: &App) {
        let names = self.device_names();
        let chosen = self
            .config
            .playback
            .device
            .as_ref()
            .and_then(|d| names.iter().position(|n| n == d));
        let s = app.global::<Settings>();
        s.set_devices(ModelRc::new(VecModel::from(
            names
                .into_iter()
                .map(SharedString::from)
                .collect::<Vec<_>>(),
        )));
        s.set_device(chosen.unwrap_or(0) as i32);
    }

    /// Play on the `i`th device of the list, at once.
    pub fn set_device(&mut self, i: usize) {
        let device = self
            .device_names()
            .get(i)
            .filter(|n| !n.is_empty())
            .cloned();
        self.config.playback.device = device.clone();
        self.save();
        if let Some(d) = &self.device {
            *d.lock() = device;
            self.session.send(Command::ReopenOutput);
        }
        self.send_eq();
        self.show_eq();
        if let Some(app) = self.ui() {
            self.show_devices(&app);
        }
    }

    pub fn set_sync_queue(&mut self, on: bool) {
        self.config.playback.sync_queue = on;
        self.save();
    }

    pub fn set_scrobble(&mut self, on: bool) {
        self.config.playback.scrobble = on;
        self.save();
    }

    /// Whether the error report leaves out the paths (UI-report-anon).
    pub fn set_anonymize(&mut self, on: bool) {
        self.config.troubleshooting.anonymize_file_names = on;
        self.save();
    }
}

/// The value in `values` nearest to `v`, as an index.
pub(super) fn nearest(values: &[u32], v: u32) -> usize {
    (0..values.len())
        .min_by_key(|&i| values[i].abs_diff(v))
        .unwrap_or(0)
}

/// A gain as the settings show it.
fn gain(db: f32) -> String {
    if db == 0.0 {
        "0.0 dB".into()
    } else {
        format!("{db:+.1} dB")
    }
}

/// A gain `by` steps on, within what the settings allow.
fn step_gain(db: f32, by: i32) -> f32 {
    let steps = (db / GAIN_STEP_DB).round() + by as f32;
    (steps * GAIN_STEP_DB).clamp(*GAIN_DB.start(), *GAIN_DB.end())
}

/// The crossfade in [`CROSSFADE_SECS`] nearest to `secs`.
pub fn crossfade_index(secs: f32) -> usize {
    CROSSFADE_SECS
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - secs).abs().total_cmp(&(b.1 - secs).abs()))
        .map_or(0, |(i, _)| i)
}

/// The language texts are shown in: for the system's, German where the system speaks German, else English.
pub(super) fn language_code(language: Language) -> &'static str {
    match language {
        Language::En => "en",
        Language::De => "de",
        Language::Auto => match sys_locale::get_locale() {
            Some(l) if l.starts_with("de") => "de",
            _ => "en",
        },
    }
}

/// Show the texts in `language`.
pub fn select_language(language: Language) {
    let code = language_code(language);
    if let Err(e) = slint::select_bundled_translation(code) {
        tracing::warn!("no texts in {code}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names (`name:` or `text:`) of the elements in `text` that begin with one of `starts`.
    fn names(text: &str, starts: &[&str]) -> std::collections::BTreeSet<String> {
        let mut out = std::collections::BTreeSet::new();
        for start in starts {
            for (i, _) in text.match_indices(start) {
                let body = &text[i..];
                let body = &body[..body.find('}').unwrap_or(body.len())];
                for key in ["name: @tr(\"", "text: @tr(\""] {
                    if let Some(at) = body.find(key) {
                        let name = &body[at + key.len()..];
                        out.insert(name[..name.find('"').unwrap_or(0)].to_string());
                        break;
                    }
                }
            }
        }
        out
    }

    /// The options of the menu whose choice is `selected: Settings.<property>;`, at the top level of their list.
    fn options(text: &str, property: &str) -> Vec<String> {
        let at = text
            .find(&format!("selected: Settings.{property};"))
            .expect("the menu");
        let list = &text[text[..at].rfind("options: [").expect("its options") + 10..at];
        let list = &list[..list.rfind("];").expect("their end")];
        let (mut out, mut depth, mut item) = (Vec::new(), 0, String::new());
        for c in list.chars() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                ',' if depth == 0 => {
                    out.push(std::mem::take(&mut item).trim().to_string());
                    continue;
                }
                _ => {}
            }
            item.push(c);
        }
        out.push(item.trim().to_string());
        out
    }

    /// The number an option shows, 0 for one without (off, the original file); in MiB for sizes in GB.
    fn shown(option: &str) -> f64 {
        let plain: String = option
            .split('{')
            .map(|part| part.split_once('}').map_or(part, |(_, rest)| rest))
            .collect();
        let numbers: Vec<f64> = plain
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|n| n.parse().ok())
            .collect();
        let n = numbers.last().copied().unwrap_or(0.0);
        if option.contains("GB") { n * 1024.0 } else { n }
    }

    /// The menus of Settings offer the values every player offers (`core::settings::choices`), in their order.
    #[test]
    fn the_menus_offer_the_shared_choices() {
        use infrasonic_core::settings::choices::{CACHE_MB, PRELOAD_SONGS};
        let settings = include_str!("../../ui/settings.slint").replace("\r\n", "\n");
        let numbers = |property: &str| -> Vec<f64> {
            options(&settings, property)
                .iter()
                .map(|o| shown(o))
                .collect()
        };
        let f = |v: &[u32]| v.iter().map(|&v| f64::from(v)).collect::<Vec<_>>();
        assert_eq!(numbers("bit-rate"), f(&BIT_RATES));
        assert_eq!(options(&settings, "format").len(), FORMATS.len());
        let crossfades: Vec<f64> = CROSSFADE_SECS.iter().map(|&s| f64::from(s)).collect();
        assert_eq!(numbers("crossfade"), crossfades);
        assert_eq!(numbers("seek-step"), f(&SEEK_STEPS));
        assert_eq!(numbers("resume"), f(&RESUME_MINUTES));
        // As when streaming, then the bit rates.
        assert_eq!(numbers("keep-quality")[1..], f(&BIT_RATES));
        assert_eq!(numbers("preload"), f(&PRELOAD_SONGS));
        let sizes: Vec<f64> = CACHE_MB.iter().map(|&mb| mb as f64).collect();
        assert_eq!(numbers("cache"), sizes);
    }

    /// Every setting row and heading of the settings' groups is in the index the search looks in, and nothing else.
    #[test]
    fn the_settings_search_finds_every_setting() {
        // Checked out on Windows, the files may end their lines with \r\n.
        let settings = include_str!("../../ui/settings.slint").replace("\r\n", "\n");
        let vis = include_str!("../../ui/vis.slint").replace("\r\n", "\n");
        let index = &settings[settings.find("global SettingIndex").expect("the index")..];
        let index = &index[..index.find("\n}\n").expect("its end")];
        let listed = names(index, &["{ group:"]);
        // The groups, without the server form, whose boxes belong to a server.
        let groups = &settings[settings.find("component GroupItem").expect("the groups")..];
        let (before, after) = groups.split_once("component ServerForm").expect("the form");
        let after = &after[after.find("\ncomponent ").expect("after the form")..];
        let mut shown = names(before, &["SettingRow {", "GroupHead {"]);
        shown.extend(names(after, &["SettingRow {", "GroupHead {"]));
        let vis = &vis[vis
            .find("component VisualizerGroup")
            .expect("the visualizer group")..];
        shown.extend(names(vis, &["SettingRow {", "SettingsHeading {"]));
        assert_eq!(listed, shown);
    }

    #[test]
    fn choices_and_gains() {
        assert_eq!(crossfade_index(0.0), 0);
        assert_eq!(crossfade_index(5.1), 3);
        assert_eq!(crossfade_index(30.0), CROSSFADE_SECS.len() - 1);
        assert_eq!(nearest(&BIT_RATES, 300), 1);
        assert_eq!(nearest(&RESUME_MINUTES, 0), 0);
        assert_eq!(nearest(&RESUME_MINUTES, 20), 3);
        assert_eq!(step_gain(1.2, 1), 1.5);
        assert_eq!(step_gain(14.5, 3), 15.0);
        assert_eq!(gain(-1.5), "-1.5 dB");
    }
}

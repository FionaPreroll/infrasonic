// SPDX-License-Identifier: GPL-3.0-only
//! The equalizer (PLAY-eq): its bands, preamp and presets per output device, kept in the configuration, played by
//! the engine, drawn as a curve, with the spectrum of what plays behind it. Its state is its own: nothing outside
//! this module reaches its fields.

use std::cell::RefCell;
use std::rc::Weak;
use std::sync::Arc;

use infrasonic_core::comfort::{EQ_MAX_DB, EQ_PRESETS};
use infrasonic_core::config::EqPreset;
use infrasonic_core::engine::Command;
use infrasonic_core::engine::output::OutputSpec;
use infrasonic_core::engine::scope::{Scope, ScopeReader};
use infrasonic_core::engine::spectrum::{Ballistics, Spectrum};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Desktop, with};
use crate::ui::{App, Ask, EqChoice, EqPanel, Library, Panel, Queue};

/// The spectrum behind the curve while it is shown, and whether the equalizer changed since the settings were last
/// saved.
#[derive(Debug, Default)]
pub struct Equalizer {
    meter: Option<Meter>,
    changed: bool,
}

/// The equalizer's callbacks.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let eq = app.global::<EqPanel>();
    let w = on();
    eq.on_set_on(move |on| with(&w, move |d| d.set_eq_on(on)));
    let w = on();
    eq.on_choose(move |i| with(&w, move |d| d.choose_eq(i.max(0) as usize)));
    let w = on();
    eq.on_set_gain(move |i, db| with(&w, move |d| d.set_eq_gain(i.max(0) as usize, db)));
    let w = on();
    eq.on_set_preamp(move |db| with(&w, move |d| d.set_eq_preamp(db)));
    let w = on();
    eq.on_set_spectrum(move |on| with(&w, move |d| d.set_eq_spectrum(on)));
    let w = on();
    eq.on_set_per_device(move |on| with(&w, move |d| d.set_eq_per_device(on)));
    let w = on();
    eq.on_frame(move || with(&w, |d| d.eq_frame()));
    let w = on();
    eq.on_curve_resized(move || with(&w, |d| d.show_eq()));
    let w = on();
    eq.on_save(move || with(&w, |d| d.ask_preset(Ask::SavePreset)));
    let w = on();
    eq.on_rename(move || with(&w, |d| d.ask_preset(Ask::RenamePreset)));
    let w = on();
    eq.on_delete(move || with(&w, |d| d.ask_preset(Ask::DeletePreset)));
}

impl Desktop {
    /// Keep the equalizer if it changed, and let the spectrum go while it is not shown.
    pub(super) fn equalizer_tick(&mut self) {
        if std::mem::take(&mut self.equalizer.changed) {
            self.save();
        }
        let shown = self
            .ui()
            .is_some_and(|app| app.global::<Queue>().get_panel() == Panel::Equalizer);
        if !(shown && self.config.equalizer.spectrum) {
            self.equalizer.meter = None;
        }
    }

    /// The output device the equalizer is for: the one chosen, "" for the system's.
    pub(super) fn device_name(&self) -> String {
        self.config.playback.device.clone().unwrap_or_default()
    }

    /// Let the engine play the equalizer of the output device.
    pub(super) fn send_eq(&self) {
        let eq = self.config.equalizer.of(&self.device_name());
        self.session.send(Command::SetEqualizer(eq.engine()));
    }

    /// Show the equalizer of the output device, and the presets.
    pub(super) fn show_eq(&self) {
        let Some(app) = self.ui() else { return };
        let panel = app.global::<EqPanel>();
        let all = &self.config.equalizer;
        let eq = all.of(&self.device_name());
        let bands = infrasonic_core::engine::Equalizer::new(eq.preamp_db, &eq.gains_db);
        let choices: Vec<(EqChoice, Vec<f32>)> = all
            .presets
            .iter()
            .map(|p| {
                let c = EqChoice {
                    id: p.name.as_str().into(),
                    name: p.name.as_str().into(),
                    own: true,
                };
                (c, p.gains_db.clone())
            })
            .chain(EQ_PRESETS.iter().map(|(id, gains)| {
                let c = EqChoice {
                    id: (*id).into(),
                    name: (*id).into(),
                    own: false,
                };
                (c, gains.to_vec())
            }))
            .collect();
        let preset = choices
            .iter()
            .position(|(_, g)| g.as_slice() == bands.gains_db.as_slice());
        panel.set_on(eq.on);
        panel.set_gains(ModelRc::new(VecModel::from(bands.gains_db.to_vec())));
        panel.set_preamp(bands.preamp_db);
        panel.set_headroom(bands.headroom_db() - bands.preamp_db);
        let size = (panel.get_curve_width(), panel.get_curve_height());
        panel.set_curve(curve(&bands, size).into());
        panel.set_presets(ModelRc::new(VecModel::from(
            choices.into_iter().map(|(c, _)| c).collect::<Vec<_>>(),
        )));
        panel.set_preset(preset.map_or(-1, |i| i as i32));
        panel.set_spectrum(all.spectrum);
        panel.set_per_device(all.per_device);
        panel.set_device(self.device_name().into());
    }

    /// Change the equalizer of the output device, play it, show it, and keep it with the next tick.
    fn change_eq(&mut self, change: impl FnOnce(&mut infrasonic_core::config::EqualizerConfig)) {
        let device = self.device_name();
        change(self.config.equalizer.of_mut(&device));
        self.equalizer.changed = true;
        self.send_eq();
        self.show_eq();
    }

    pub fn set_eq_on(&mut self, on: bool) {
        self.change_eq(|eq| eq.on = on);
    }

    /// Take the `i`th preset's bands, as the list shows it.
    pub fn choose_eq(&mut self, i: usize) {
        let own = &self.config.equalizer.presets;
        let gains = match own.get(i) {
            Some(p) => p.gains_db.clone(),
            None => match EQ_PRESETS.get(i - own.len()) {
                Some((_, g)) => g.to_vec(),
                None => return,
            },
        };
        self.change_eq(|eq| eq.gains_db = gains);
    }

    pub fn set_eq_gain(&mut self, band: usize, db: f32) {
        self.change_eq(|eq| {
            if let Some(g) = eq.gains_db.get_mut(band) {
                *g = db.clamp(-EQ_MAX_DB, EQ_MAX_DB);
            }
        });
    }

    pub fn set_eq_preamp(&mut self, db: f32) {
        self.change_eq(|eq| eq.preamp_db = db.clamp(-EQ_MAX_DB, EQ_MAX_DB));
    }

    pub fn set_eq_spectrum(&mut self, on: bool) {
        self.config.equalizer.spectrum = on;
        self.equalizer.changed = true;
        self.show_eq();
    }

    /// Keep an equalizer for each output device, starting with the one for all; or one for all again.
    pub fn set_eq_per_device(&mut self, on: bool) {
        self.config.equalizer.per_device = on;
        let device = self.device_name();
        self.config.equalizer.of_mut(&device);
        self.equalizer.changed = true;
        self.send_eq();
        self.show_eq();
    }

    /// The own preset the bands are, if any.
    fn own_preset(&self) -> Option<usize> {
        let gains = &self.config.equalizer.of(&self.device_name()).gains_db;
        self.config
            .equalizer
            .presets
            .iter()
            .position(|p| &p.gains_db == gains)
    }

    /// Ask in the dialog for a name to save the bands under, a new name for the own preset they are, or whether
    /// to delete it.
    pub fn ask_preset(&self, ask: Ask) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        let name = self
            .own_preset()
            .map(|i| self.config.equalizer.presets[i].name.clone())
            .unwrap_or_default();
        lib.set_ask_text(if ask == Ask::RenamePreset {
            name.as_str().into()
        } else {
            SharedString::new()
        });
        lib.set_ask_subject(name.into());
        lib.set_ask(ask);
    }

    pub(super) fn answer_preset(&mut self, ask: Ask, name: String) {
        let own = self.own_preset();
        let gains = self
            .config
            .equalizer
            .of(&self.device_name())
            .gains_db
            .clone();
        let presets = &mut self.config.equalizer.presets;
        match (ask, own) {
            (Ask::SavePreset, _) if !name.is_empty() => {
                presets.retain(|p| p.name != name);
                presets.push(EqPreset {
                    name,
                    gains_db: gains,
                });
                presets.sort_by_cached_key(|p| p.name.to_lowercase());
            }
            (Ask::RenamePreset, Some(i)) if !name.is_empty() => presets[i].name = name,
            (Ask::DeletePreset, Some(i)) => {
                presets.remove(i);
            }
            _ => return,
        }
        self.save();
        self.show_eq();
    }

    /// Read the spectrum of what plays for the bars behind the curve.
    pub fn eq_frame(&mut self) {
        let Some(scope) = &self.scope else { return };
        let meter = self
            .equalizer
            .meter
            .get_or_insert_with(|| Meter::new(scope));
        let levels = meter.read();
        if let Some(app) = self.ui() {
            app.global::<EqPanel>()
                .set_levels(ModelRc::new(VecModel::from(levels)));
        }
    }
}

/// The bands' response as a path `width` × `height`, 0 dB in the middle and ±12 dB at the edges. Each band has an
/// octave of the width, its frequency in the middle, as the points to drag are placed.
fn curve(eq: &infrasonic_core::engine::Equalizer, (width, height): (f32, f32)) -> String {
    const POINTS: usize = 120;
    let at = |i: usize| i as f64 / (POINTS - 1) as f64;
    let freqs: Vec<f64> = (0..POINTS)
        .map(|i| 31.25 * 2f64.powf(at(i) * 10.0 - 0.5))
        .collect();
    let (w, h) = (f64::from(width), f64::from(height));
    let mut path = String::new();
    for (i, db) in eq.response_db(&freqs).into_iter().enumerate() {
        let y = h / 2.0 - db.clamp(-12.0, 12.0) / 24.0 * h;
        let x = at(i) * w;
        path.push_str(&format!("{}{x:.1} {y:.1} ", if i == 0 { "M" } else { "L" }));
    }
    path
}

/// The spectrum of what the output plays, as bars from 0 to 1.
struct Meter {
    reader: ScopeReader,
    spec: OutputSpec,
    spectrum: Spectrum,
    ballistics: Ballistics,
    pcm: Vec<f32>,
    levels: Vec<f32>,
    last: std::time::Instant,
}

impl std::fmt::Debug for Meter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Meter").finish_non_exhaustive()
    }
}

/// Bars behind the curve, and the levels they span in dB.
const BARS: usize = 40;
const BAR_FLOOR_DB: f32 = -80.0;

impl Meter {
    fn new(scope: &Arc<Scope>) -> Self {
        let spec = scope.format().unwrap_or(OutputSpec {
            sample_rate: 48_000,
            channels: 2,
        });
        // A quarter second of audio: it is read some thirty times a second.
        let capacity = spec.sample_rate as usize / 4 * spec.channels;
        Self {
            reader: scope.open(capacity),
            spec,
            spectrum: Spectrum::new(spec.sample_rate, BARS),
            ballistics: Ballistics::default(),
            pcm: Vec::new(),
            levels: Vec::new(),
            last: std::time::Instant::now(),
        }
    }

    fn read(&mut self) -> Vec<f32> {
        self.pcm.clear();
        self.reader.read(&mut self.pcm);
        if let Some(spec) = self.reader.format()
            && spec != self.spec
        {
            self.spec = spec;
            self.spectrum = Spectrum::new(spec.sample_rate, BARS);
            self.pcm.clear();
        }
        self.spectrum.push(&self.pcm, self.spec.channels);
        self.spectrum.analyze(&mut self.levels);
        let now = std::time::Instant::now();
        self.ballistics.update(
            &self.levels,
            now.duration_since(self.last).as_secs_f32(),
            0.3,
        );
        self.last = now;
        self.ballistics
            .levels()
            .iter()
            .map(|db| ((db - BAR_FLOOR_DB) / -BAR_FLOOR_DB).clamp(0.0, 1.0))
            .collect()
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! The error report (Settings › Troubleshooting), a text file for the developer: what the player
//! runs on and how it is set up, how each visualizer preset ran, and what the page and its
//! workers logged. The log stays in the browser across reloads, so that a report made after a
//! reload still has what went wrong before.

use std::cell::Cell;

use infrasonic_core::diagnostics::{self, Journal, Line, format_time, now_ms};
use infrasonic_visualizer::performance;
use js_sys::Array;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

use super::App;
use super::player::BackendKind;
use crate::store;

/// Bytes of log the browser keeps at most (its storage holds about 5 MB for everything).
const KEPT_BYTES: usize = 128 << 10;

thread_local! {
    static JOURNAL: Journal = Journal::default();
    static SAVING: Cell<bool> = const { Cell::new(false) };
}

/// Keep what the page logs, after the lines of earlier visits.
pub fn start() {
    JOURNAL.with(|j| store::load_log().into_iter().for_each(|l| j.push(l)));
    crate::js::log_to(push);
}

/// Keep `line` (the page's or a worker's), in the browser's storage a moment later.
pub fn push(line: Line) {
    JOURNAL.with(|j| j.push(line));
    if SAVING.replace(true) {
        return;
    }
    let save = Closure::once_into_js(|| {
        SAVING.set(false);
        let mut lines = JOURNAL.with(Journal::lines);
        let mut bytes = 0;
        let first = lines
            .iter()
            .rposition(|l| {
                bytes += l.message.len() + l.target.len() + 32;
                bytes > KEPT_BYTES
            })
            .map_or(0, |i| i + 1);
        store::save_log(&lines.split_off(first));
    });
    if let Some(w) = web_sys::window() {
        let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(save.unchecked_ref(), 1000);
    }
}

/// Download the report.
pub fn export(app: App) {
    let presets = performance::table(&app.vis.performance.get_value());
    let log = JOURNAL.with(Journal::text);
    let anonymous = app
        .settings
        .with_untracked(|s| s.shared.troubleshooting.anonymize_file_names);
    let text = diagnostics::report(
        &about(app),
        &[
            ("Visualizer: presets, slowest first", &presets),
            ("Log", &log),
        ],
        anonymous,
    );
    let stamp = format_time(now_ms()).replace([' ', ':'], "-");
    download(&format!("infrasonic-report-{}.txt", &stamp[..16]), &text);
}

/// What the report is about: the browser, the server and the settings that matter.
fn about(app: App) -> String {
    let window = web_sys::window();
    let agent = window
        .as_ref()
        .and_then(|w| w.navigator().user_agent().ok())
        .unwrap_or_default();
    let size = |v: Option<JsValue>| v.and_then(|v| v.as_f64()).unwrap_or(0.0);
    let (width, height, ratio) = window.as_ref().map_or((0.0, 0.0, 0.0), |w| {
        (
            size(w.inner_width().ok()),
            size(w.inner_height().ok()),
            w.device_pixel_ratio(),
        )
    });
    let server = app
        .info
        .get_untracked()
        .map_or_else(|| "not connected".into(), |i| diagnostics::server(&i));
    let s = app.settings.get_untracked();
    let player = match app.player.active.get_untracked() {
        Some(BackendKind::Engine) => "engine",
        Some(BackendKind::Element) => "audio element",
        None => "none",
    };
    let p = &s.shared.playback;
    let streaming = match p.max_bit_rate {
        0 => "original files".into(),
        k => format!("{k} kbit/s {}", p.format),
    };
    let sound = format!(
        "ReplayGain {:?} {:+} dB, crossfade {} s, speed {}, equalizer {}",
        p.replay_gain,
        p.replay_gain_preamp,
        p.crossfade_secs,
        p.speed_music,
        if s.equalizer_on { "on" } else { "off" }
    );
    let v = app.vis.prefs.get_untracked();
    let visualizer = if super::vis::supported() {
        let fps = match v.fps {
            0 => "Auto".to_owned(),
            n => format!("{n} fps"),
        };
        format!(
            "{fps}, HD {}, {} s per preset; {}",
            if v.hd { "on" } else { "off" },
            v.seconds,
            app.vis.summary.get_value()
        )
    } else {
        "no WebGPU here".into()
    };
    format!(
        "App: infrasonic {} (web player)\nBrowser: {agent}\nWindow: {width}x{height}, pixel ratio {ratio}\n\
         Server: {server}\nPlayer: {player} (setting: {})\nStreaming: {streaming}\nSound: {sound}\n\
         Visualizer: {visualizer}\n",
        super::settings::BUILD.version,
        s.backend,
    )
}

/// Let the browser save `text` as the file `name`.
fn download(name: &str, text: &str) -> Option<()> {
    let options = BlobPropertyBag::new();
    options.set_type("text/plain;charset=utf-8");
    let blob = Blob::new_with_str_sequence_and_options(&Array::of1(&text.into()), &options).ok()?;
    let url = Url::create_object_url_with_blob(&blob).ok()?;
    let window = web_sys::window()?;
    let a: HtmlAnchorElement = window
        .document()?
        .create_element("a")
        .ok()?
        .dyn_into()
        .ok()?;
    a.set_href(&url);
    a.set_download(name);
    a.click();
    let revoke = Closure::once_into_js(move || {
        let _ = Url::revoke_object_url(&url);
    });
    window
        .set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 60_000)
        .ok()?;
    Some(())
}

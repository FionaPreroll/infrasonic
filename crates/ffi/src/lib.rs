// SPDX-License-Identifier: GPL-3.0-only
//! The Kotlin interface of infrasonic, generated with [UniFFI](https://mozilla.github.io/uniffi-rs/).
//!
//! The Android app talks to one [`Infrasonic`] object: it connects to a server, browses the
//! library through async methods and controls the Rust playback engine. Playback events reach
//! the app through a [`PlayerListener`].
//!
//! Write the bindings with
//! `cargo run -p infrasonic-ffi --features bindgen --bin uniffi-bindgen -- generate --library <libinfrasonic_ffi.so> --language kotlin --out-dir <dir>`
//! (`android/build-rust.sh` does this and builds the libraries for all Android ABIs).

mod android;
mod app;
mod comfort;
mod export;
mod local;
mod presets;
mod settings;
mod tv;
mod types;

pub use app::{Infrasonic, PlayerCommand, PlayerListener};
pub use comfort::*;
pub use local::*;
pub use presets::*;
pub use settings::*;
pub use tv::*;
pub use types::*;

uniffi::setup_scaffolding!();

use std::sync::{Arc, OnceLock};

use infrasonic_core::diagnostics::{self, Journal};
use infrasonic_visualizer::performance;
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;

/// The journal of this process ([`init_logging`]).
static JOURNAL: OnceLock<Arc<Journal>> = OnceLock::new();

/// Log at `level` (`error`, `warn`, `info`, `debug` or `trace`): to logcat on Android, and into a
/// journal in `log_dir` that keeps earlier runs too, for the error report
/// ([`Infrasonic::error_report`]). Panics are logged as errors. Only the first call has an effect.
#[uniffi::export]
pub fn init_logging(level: String, log_dir: String) {
    JOURNAL.get_or_init(|| {
        let journal = Arc::new(Journal::with_file(
            std::path::Path::new(&log_dir).join("infrasonic.log"),
        ));
        let sink = Arc::clone(&journal);
        let registry =
            tracing_subscriber::registry().with(diagnostics::layer(move |l| sink.push(l)));
        #[cfg(target_os = "android")]
        let registry = registry.with(tracing_android::layer("infrasonic").ok());
        let _ = registry.with(log_filter(&level)).try_init();
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            tracing::error!("panic: {info}");
            previous(info);
        }));
        journal
    });
}

/// `level` for infrasonic and the app, at most `info` for the libraries: at `debug`, naga writes
/// hundreds of lines for each shader the visualizer compiles, which buried the app's own lines in
/// logcat and in the journal and slowed down the emulator in CI.
fn log_filter(level: &str) -> Targets {
    let level: LevelFilter = level.parse().unwrap_or(LevelFilter::INFO);
    Targets::new()
        .with_default(level.min(LevelFilter::INFO))
        .with_target("infrasonic", level)
        .with_target("app", level)
}

/// Log a message of the app at `level`: `error`, `warn`, or anything else for `info`.
#[uniffi::export]
pub fn log_message(level: String, message: String) {
    match level.as_str() {
        "error" => tracing::error!(target: "app", "{message}"),
        "warn" => tracing::warn!(target: "app", "{message}"),
        _ => tracing::info!(target: "app", "{message}"),
    }
}

#[uniffi::export]
impl Infrasonic {
    /// The error report for the developer: `about` (the app, the device and the settings that
    /// matter, a `name: value` per line) with the plays waiting for the server, how the
    /// visualizer's presets ran, and the log; without paths if the settings say so.
    pub fn error_report(&self, about: String) -> String {
        let presets = performance::table(&self.visualizer.performance());
        let session = self.session().ok();
        let underruns = session.as_ref().map_or_else(
            || "no session".to_string(),
            |s| s.snapshot().underruns.to_string(),
        );
        let scrobbles = session
            .as_ref()
            .map_or_else(|| "no session".to_string(), |s| s.scrobbles_waiting());
        let about = format!("{}\nScrobbles: {scrobbles}", about.trim_end());
        let log = JOURNAL.get().map(|j| j.text()).unwrap_or_default();
        diagnostics::report(
            &about,
            &[
                ("Audio: times it ran dry in this session", &underruns),
                ("Visualizer", &self.visualizer.summary()),
                ("Visualizer: presets, slowest first", &presets),
                ("Log", &log),
            ],
            self.settings().troubleshooting.anonymize_file_names,
        )
    }
}

/// Version of the Rust library, e.g. `0.1.0`.
#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_libraries_log_at_most_info() {
        use tracing::Level;
        let debug = log_filter("debug");
        assert!(debug.would_enable("infrasonic_visualizer::player", &Level::DEBUG));
        assert!(debug.would_enable("app", &Level::DEBUG));
        assert!(!debug.would_enable("naga::front", &Level::DEBUG));
        assert!(debug.would_enable("naga::front", &Level::INFO));
        let warn = log_filter("warn");
        assert!(!warn.would_enable("infrasonic_core", &Level::INFO));
        assert!(!warn.would_enable("wgpu_core", &Level::INFO));
        assert!(log_filter("nonsense").would_enable("infrasonic_core", &Level::INFO));
    }

    #[test]
    fn the_error_report_holds_what_was_logged_and_the_presets() {
        let dir = tempfile::tempdir().expect("dir");
        let path = |p: &str| dir.path().join(p).to_string_lossy().into_owned();
        init_logging("info".into(), path("logs"));
        log_message("warn".into(), "the app saw a problem".into());
        let app = Infrasonic::with_null_output(path("data"), path("cache"), 1.0).expect("app");
        let report = app.error_report("App: infrasonic test\n".into());
        assert!(report.starts_with("infrasonic error report"), "{report}");
        assert!(
            report.contains("\nApp: infrasonic test\nScrobbles: no session\n"),
            "{report}"
        );
        assert!(report.contains("== Audio: times it ran dry in this session ==\nno session\n"));
        assert!(report.contains("== Visualizer: presets, slowest first ==\n  fps"));
        assert!(
            report.contains("WARN  app: the app saw a problem"),
            "{report}"
        );
        let file = std::fs::read_to_string(dir.path().join("logs/infrasonic.log")).expect("log");
        assert!(file.contains("the app saw a problem"));

        // Anonymized, the report hides the path; the log keeps it.
        log_message(
            "warn".into(),
            "cannot read /Music/Somebody/a.mp3: bad".into(),
        );
        let mut settings = app.settings();
        settings.troubleshooting.anonymize_file_names = true;
        app.set_settings(settings);
        let report = app.error_report("App: infrasonic test\n".into());
        assert!(report.contains("app: cannot read <path "), "{report}");
        assert!(!report.contains("Somebody"), "{report}");
        let file = std::fs::read_to_string(dir.path().join("logs/infrasonic.log")).expect("log");
        assert!(file.contains("/Music/Somebody/a.mp3"));
    }
}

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
mod downloads;
mod local;
mod presets;
mod resume;
mod settings;
mod tv;
mod types;

pub use app::{Infrasonic, PlayerCommand, PlayerListener};
pub use downloads::{DownloadQueue, DownloadRun};
pub use local::*;
pub use presets::*;
pub use settings::*;
pub use tv::*;
pub use types::*;

uniffi::setup_scaffolding!();

use std::sync::{Arc, OnceLock};

use infrasonic_core::diagnostics::{self, Journal};
use infrasonic_visualizer::performance;
use tracing_subscriber::filter::LevelFilter;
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
        let filter: LevelFilter = level.parse().unwrap_or(LevelFilter::INFO);
        let sink = Arc::clone(&journal);
        let registry =
            tracing_subscriber::registry().with(diagnostics::layer(move |l| sink.push(l)));
        #[cfg(target_os = "android")]
        let registry = registry.with(tracing_android::layer("infrasonic").ok());
        let _ = registry.with(filter).try_init();
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            tracing::error!("panic: {info}");
            previous(info);
        }));
        journal
    });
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
    /// visualizer's presets ran, and the log.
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
    }
}

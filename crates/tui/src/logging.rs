// SPDX-License-Identifier: GPL-3.0-only
//! Logging into the journal: a file that keeps earlier runs too, and the lines of the log page.

use std::path::Path;
use std::sync::Arc;

use infrasonic_core::diagnostics::{self, Journal};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::{Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;

pub use infrasonic_core::diagnostics::Line as LogLine;

/// The journal the log page shows and the error report exports.
pub type LogBuffer = Arc<Journal>;

/// Install the global subscriber: everything goes into the returned journal, which also writes
/// `log_file` (if it can be opened). The level comes from `INFRASONIC_LOG` (default `info`).
pub fn init(log_file: Option<&Path>) -> LogBuffer {
    let journal = Arc::new(log_file.map_or_else(Journal::default, Journal::with_file));
    let filter = EnvFilter::try_from_env("INFRASONIC_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,symphonia=warn,zbus=warn"));
    let sink = Arc::clone(&journal);
    let _ = tracing_subscriber::registry()
        .with(diagnostics::layer(move |l| sink.push(l)).with_filter(filter))
        .try_init();
    journal
}

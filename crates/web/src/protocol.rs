// SPDX-License-Identifier: GPL-3.0-only
//! Messages between the page, the audio worker and the visualizer worker, sent as JSON strings
//! with `postMessage`. Ports, canvases and files travel next to them as transferables: the
//! AudioWorklet's port with [`ToWorker::Init`], the audio worker's end of the visualizer's port
//! with [`ToWorker::VisualizerPort`], the canvas and the other end with [`ToVisualizer::Attach`].
//!
//! The page and the workers must come from the same build: the file names carry no hash, so a
//! page opened before a deployment can load the workers of the next one. The page names its
//! [`BUILD`] in the first message to each worker ([`ToWorker::Init`], [`ToVisualizer::Attach`]);
//! a worker of another build reads only that much of it ([`page_differs`]), answers
//! [`FromWorker::Stale`] or [`FromVisualizer::Stale`] and nothing else, and the page reloads.
//! These two answers and the `build` of the first messages keep their JSON across builds
//! (`the_build_handshake_keeps_its_json`).

use infrasonic_core::diagnostics::Line;
use infrasonic_engine::{Command, Event, QueueEntry, ReplayGainConfig, Snapshot};
use infrasonic_visualizer::PresetPerformance;
use serde::{Deserialize, Serialize};

/// This build of the page and both workers. `scripts/web.sh` sets `INFRASONIC_WEB_BUILD` (its
/// `VERSION`: the tag or commit, `-dirty` for changes not committed) for all three programs.
pub const BUILD: &str = match option_env!("INFRASONIC_WEB_BUILD") {
    Some(b) => b,
    None => "dev",
};

/// Whether `text`, a message a worker received, is the first message `opening` of a page of
/// another build. Reads only the tag and `build`, so that it holds whatever else changed between
/// the builds. A page from before the handshake sends no `build`: it gets the benefit of the
/// doubt, since it would not understand the answer anyway.
pub fn page_differs(text: &str, opening: &str) -> bool {
    #[derive(Deserialize)]
    struct First {
        t: String,
        #[serde(default)]
        build: Option<String>,
    }
    serde_json::from_str::<First>(text)
        .is_ok_and(|m| m.t == opening && m.build.is_some_and(|b| b != BUILD))
}

/// Page → worker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ToWorker {
    /// Start the engine for an output at `sample_rate`. `build` is the page's [`BUILD`]; pages
    /// from before the handshake send none (and still play).
    Init {
        #[serde(default)]
        build: String,
        sample_rate: u32,
        volume: u8,
        replay_gain: ReplayGainConfig,
    },
    /// Stream URLs of track ids used by the commands that follow.
    Urls {
        urls: Vec<(String, String)>,
    },
    Command {
        cmd: Command,
    },
    /// The port to the visualizer worker comes with it.
    VisualizerPort,
    /// Send what plays to the visualizer worker, or no longer. `output_latency_ms` is how long
    /// the browser takes from the worklet to the speakers.
    Visualize {
        on: bool,
        output_latency_ms: u32,
    },
}

/// Worker → page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum FromWorker {
    Event {
        event: Event,
    },
    /// The engine state without the queue (that comes with [`FromWorker::Queue`]).
    Status {
        snapshot: Snapshot,
        /// Songs downloaded and kept in memory, and songs still loading.
        cached: usize,
        loading: usize,
    },
    Queue {
        entries: Vec<QueueEntry>,
    },
    /// A download or decoder problem worth showing.
    Error {
        text: String,
    },
    /// What the worker logged, for the error report.
    Log {
        line: Line,
    },
    /// The page is of another build than this worker (`build`); the worker does nothing more.
    Stale {
        build: String,
    },
}

/// Page → visualizer worker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ToVisualizer {
    /// Render into the canvas that comes with it, `width` x `height` pixels; the audio port
    /// comes along the first time. `build` is the page's [`BUILD`]; pages from before the
    /// handshake send none.
    Attach {
        #[serde(default)]
        build: String,
        width: u32,
        height: u32,
    },
    Resize {
        width: u32,
        height: u32,
    },
    /// Whether the page shows the canvas: the worker renders only while it does.
    Visible {
        on: bool,
    },
    /// Read the presets of these archives; later ones win.
    Collections {
        sources: Vec<Source>,
    },
    Settings {
        settings: infrasonic_visualizer::Settings,
    },
    Order {
        order: infrasonic_visualizer::Order,
    },
    Next,
    Previous,
    Show {
        id: String,
    },
    Hold {
        on: bool,
    },
    /// What Auto found on this device before, as the worker reported it.
    Auto {
        memory: infrasonic_visualizer::AutoMemory,
    },
    /// Forget what Auto found and measure the device anew.
    Remeasure,
    /// The cover of the song that plays, for the colours of the cover scheme.
    Cover {
        url: Option<String>,
    },
    /// Download the full collection from the player's site into the browser's storage, checked
    /// against the index's size and SHA-256 and its own manifest.
    Install {
        url: String,
        version: u32,
        sha256: String,
        bytes: u64,
    },
    /// Keep the archive the user picked (it comes with the message as `file`).
    Import {
        name: String,
    },
    /// Delete an archive from the browser's storage.
    Remove {
        name: String,
    },
}

/// An archive of presets: on the player's own site, or in the browser's storage (the origin
/// private file system) under `name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum Source {
    Url { url: String },
    Stored { name: String },
}

/// Visualizer worker → page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum FromVisualizer {
    /// The preset on screen, whether it is held, why rendering stopped, if it did, and whether Auto measures the
    /// device.
    State {
        current: Option<String>,
        held: bool,
        error: Option<String>,
        measuring: bool,
    },
    /// Ids of all presets (the collections' sorted, then the scenes), and the sources that could
    /// not be read.
    Presets {
        ids: Vec<String>,
        failed: Vec<String>,
    },
    /// Two colours of the cover (dark, bright), or none.
    Cover { colours: Option<([u8; 3], [u8; 3])> },
    /// How an [`ToVisualizer::Install`] or [`ToVisualizer::Import`] goes.
    Storing { step: Storing },
    /// What the worker logged, for the error report.
    Log { line: Line },
    /// How each preset ran, what Auto found (for the page to keep) and how it renders now, every few seconds while
    /// it renders.
    Performance {
        presets: Vec<PresetPerformance>,
        auto: infrasonic_visualizer::AutoMemory,
        summary: String,
    },
    /// The page is of another build than this worker (`build`); the worker does nothing more.
    Stale { build: String },
}

/// A download or import into the browser's storage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum Storing {
    Loading {
        done: u64,
        of: u64,
    },
    Checking,
    Installed {
        version: u32,
        presets: usize,
    },
    Imported {
        name: String,
        stored: String,
        presets: usize,
    },
    /// It failed: why, for the page to say, and what went wrong, for the console.
    Failed {
        problem: Problem,
        detail: String,
    },
}

pub use infrasonic_visualizer::bundle::{Failure, Problem};

impl ToWorker {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

impl FromWorker {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

impl ToVisualizer {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

impl FromVisualizer {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Parse a message; `None` for anything else that arrives on the port.
pub fn parse<T: for<'de> Deserialize<'de>>(text: &str) -> Option<T> {
    serde_json::from_str(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use infrasonic_engine::{PlayState, RepeatMode, Track};

    #[test]
    fn messages_roundtrip() {
        let mut t = Track::new("id1", "Song");
        t.duration = Some(3.5);
        let msgs = [
            ToWorker::Init {
                build: BUILD.into(),
                sample_rate: 48_000,
                volume: 80,
                replay_gain: ReplayGainConfig::default(),
            },
            ToWorker::Urls {
                urls: vec![("id1".into(), "https://x/rest/stream?id=id1".into())],
            },
            ToWorker::Command {
                cmd: Command::SetQueue {
                    tracks: vec![t.clone()],
                    start: 0,
                    position: 1.5,
                    play: true,
                },
            },
            ToWorker::Command {
                cmd: Command::SetRepeat(RepeatMode::All),
            },
            ToWorker::Command {
                cmd: Command::Seek(10.0),
            },
        ];
        for m in msgs {
            assert_eq!(parse::<ToWorker>(&m.to_json()), Some(m));
        }
        let back = FromWorker::Event {
            event: Event::StateChanged(PlayState::Playing),
        };
        assert_eq!(parse::<FromWorker>(&back.to_json()), Some(back));
        let log = FromWorker::Log {
            line: Line::now(tracing::Level::WARN, "infrasonic_engine", "cannot decode"),
        };
        assert_eq!(parse::<FromWorker>(&log.to_json()), Some(log));
        assert_eq!(parse::<ToWorker>("{\"t\":\"nope\"}"), None);
    }

    #[test]
    fn visualizer_messages_roundtrip() {
        let msgs = [
            ToVisualizer::Attach {
                build: BUILD.into(),
                width: 640,
                height: 360,
            },
            ToVisualizer::Collections {
                sources: vec![
                    Source::Url {
                        url: "visualizer/starter.zip".into(),
                    },
                    Source::Stored {
                        name: "collection-1.zip".into(),
                    },
                ],
            },
            ToVisualizer::Settings {
                settings: infrasonic_visualizer::Settings::default(),
            },
            ToVisualizer::Order {
                order: infrasonic_visualizer::Order::default(),
            },
            ToVisualizer::Show {
                id: "Dancer/one.milk".into(),
            },
            ToVisualizer::Auto {
                memory: infrasonic_visualizer::AutoMemory::default(),
            },
            ToVisualizer::Remeasure,
        ];
        for m in msgs {
            assert_eq!(parse::<ToVisualizer>(&m.to_json()), Some(m));
        }
        for back in [
            FromVisualizer::Cover {
                colours: Some(([1, 2, 3], [4, 5, 6])),
            },
            FromVisualizer::Storing {
                step: Storing::Failed {
                    problem: Problem::TooLarge,
                    detail: "the archive is too large".into(),
                },
            },
            FromVisualizer::Performance {
                presets: vec![PresetPerformance {
                    id: "Dancer/one.milk".into(),
                    seconds: 30.0,
                    frames: 540,
                    target_fps: 30,
                    side: 1280,
                    slowest_fps: 12.0,
                    longest_frame_ms: 250,
                    load_ms: 800,
                    first_frame_ms: 120,
                    blend_frame_ms: 70,
                    gpu_ms: 21.5,
                    gpu_frames: 14,
                    cpu_ms: 6.5,
                    cpu_frames: 400,
                }],
                auto: infrasonic_visualizer::AutoMemory {
                    device: "Mali-G52 (Gl)".into(),
                    renderer: infrasonic_visualizer::RENDERER,
                    presets: [(
                        "Dancer/one.milk".to_owned(),
                        infrasonic_visualizer::Remembered {
                            level: 2,
                            best: 1,
                            slow: true,
                        },
                    )]
                    .into(),
                    start: Some(1),
                },
                summary: "now 30 fps at 1280x720 (Auto)".into(),
            },
        ] {
            assert_eq!(parse::<FromVisualizer>(&back.to_json()), Some(back));
        }
    }

    #[test]
    fn the_build_handshake_keeps_its_json() {
        // What a page and a worker of different builds must both still read.
        assert_eq!(
            FromWorker::Stale {
                build: "web-v1.0.0".into()
            }
            .to_json(),
            r#"{"t":"Stale","build":"web-v1.0.0"}"#
        );
        assert_eq!(
            FromVisualizer::Stale {
                build: "web-v1.0.0".into()
            }
            .to_json(),
            r#"{"t":"Stale","build":"web-v1.0.0"}"#
        );
        let init = ToWorker::Init {
            build: "abc".into(),
            sample_rate: 48_000,
            volume: 80,
            replay_gain: ReplayGainConfig::default(),
        }
        .to_json();
        assert!(init.starts_with(r#"{"t":"Init","build":"abc","#), "{init}");
        let attach = ToVisualizer::Attach {
            build: "abc".into(),
            width: 1,
            height: 1,
        }
        .to_json();
        assert!(
            attach.starts_with(r#"{"t":"Attach","build":"abc","#),
            "{attach}"
        );
    }

    #[test]
    fn a_worker_knows_a_page_of_another_build() {
        let other = |build: &str| ToWorker::Init {
            build: build.into(),
            sample_rate: 48_000,
            volume: 80,
            replay_gain: ReplayGainConfig::default(),
        };
        assert!(!page_differs(&other(BUILD).to_json(), "Init"));
        assert!(page_differs(&other("web-v0.0.1").to_json(), "Init"));
        // Whatever else the other build changed in its first message.
        assert!(page_differs(
            r#"{"t":"Init","build":"x","rate":"no"}"#,
            "Init"
        ));
        assert!(page_differs(r#"{"t":"Attach","build":"x"}"#, "Attach"));
        // Only the first message counts, and pages from before the handshake name no build.
        assert!(!page_differs(r#"{"t":"Command","build":"x"}"#, "Init"));
        assert!(!page_differs(r#"{"t":"Init","sample_rate":48000}"#, "Init"));
        assert!(!page_differs("not json", "Init"));
    }

    #[test]
    fn pages_from_before_the_handshake_still_start_the_workers() {
        // What such a page sends: the first messages as they are, without `build`.
        let without_build = |json: String| {
            let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
            v.as_object_mut().unwrap().remove("build");
            v.to_string()
        };
        let init = ToWorker::Init {
            build: String::new(),
            sample_rate: 48_000,
            volume: 80,
            replay_gain: ReplayGainConfig::default(),
        };
        let old = without_build(init.to_json());
        assert!(!old.contains("build"));
        assert!(!page_differs(&old, "Init"));
        assert_eq!(parse::<ToWorker>(&old), Some(init));
        let attach = ToVisualizer::Attach {
            build: String::new(),
            width: 300,
            height: 150,
        };
        let old = without_build(attach.to_json());
        assert!(!page_differs(&old, "Attach"));
        assert_eq!(parse::<ToVisualizer>(&old), Some(attach));
    }
}

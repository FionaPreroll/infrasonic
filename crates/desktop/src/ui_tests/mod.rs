// SPDX-License-Identifier: GPL-3.0-only
//! The window drawn without a display, scenario by scenario. Each test starts the player on a thread of its own
//! (Slint keeps one platform per thread, so the scenarios run side by side) with its own files and configuration,
//! and goes through one area of the player at the three widths of docs/design.md, dark and light. With
//! `INFRASONIC_SCREENSHOTS` set, every picture taken is saved there as PNG, for pull requests.
//!
//! - `library`: the albums and the player bar, the album page, artists, genres and search, local folders, the tag
//!   editor.
//! - `history`: back and forward through the pages visited.
//! - `player`: the queue, lyrics, equalizer and player menu; the visualizer; files the system opens with the player.
//! - `settings`: the sidebar and the settings search, the keys, playback, troubleshooting and About.
//! - `servers`: the servers of the end-to-end tests added through the form; podcasts and radio of a server of the
//!   test's.
//! - `clicks`: every control of every page, menu and dialog clicked (`controls` finds and clicks them), beside a server
//!   of the test's (`stub`) and without one.
//! - `soak`: random actions against the servers for a long time.

mod clicks;
mod controls;
mod history;
mod library;
mod player;
mod servers;
mod settings;
mod soak;
mod stub;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use infrasonic_core::engine::output::{NullOutputFactory, OutputSpec};
use infrasonic_core::engine::{PlayState, QueueEntry, Snapshot};
use infrasonic_core::local::LocalLibrary;
use infrasonic_core::{Config, Paths};
use infrasonic_subsonic as ss;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::{ComponentHandle, Rgb8Pixel};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::desktop::{self, Desktop, Msg};
use crate::ui::{App, Settings, Theme, Tokens};

/// Slint without a display: the window drawn by its software renderer, on a clock the test moves, so that
/// animations (a theme's colours) have ended before a picture is taken.
struct Headless(Rc<MinimalSoftwareWindow>, Rc<Cell<Duration>>);

impl slint::platform::Platform for Headless {
    fn create_window_adapter(
        &self,
    ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.1.get()
    }
}

pub(super) struct Screen {
    pub(super) window: Rc<MinimalSoftwareWindow>,
    pub(super) clock: Rc<Cell<Duration>>,
    app: App,
    pub(super) desktop: Rc<std::cell::RefCell<Desktop>>,
    pub(super) from: UnboundedReceiver<Msg>,
    shots: Option<PathBuf>,
}

impl Screen {
    /// Let time pass, draw at `width` × `height`, and handle what the threads sent, until nothing more comes
    /// for a while; the last picture.
    pub(super) fn settle(&mut self, width: u32, height: u32) -> Vec<Rgb8Pixel> {
        self.window
            .set_size(slint::PhysicalSize::new(width, height));
        let mut pixels = vec![Rgb8Pixel::default(); (width * height) as usize];
        let mut quiet = 0;
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while quiet < 10 {
            assert!(
                std::time::Instant::now() < deadline,
                "the window does not settle"
            );
            self.clock
                .set(self.clock.get() + Duration::from_millis(500));
            slint::platform::update_timers_and_animations();
            self.window.request_redraw();
            self.window.draw_if_needed(|r| {
                r.render(&mut pixels, width as usize);
            });
            let mut came = false;
            while let Ok(msg) = self.from.try_recv() {
                self.desktop.borrow_mut().handle(msg);
                came = true;
            }
            quiet = if came { 0 } else { quiet + 1 };
            std::thread::sleep(Duration::from_millis(20));
        }
        pixels
    }

    /// Settle until `done`: the threads may take longer than the window to settle, on slow runners.
    pub(super) fn until(&mut self, what: &str, done: impl Fn() -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while !done() {
            assert!(std::time::Instant::now() < deadline, "{what}");
            self.settle(1280, 800);
        }
    }

    /// Draw dark and light, check each is more than its ground, and save it as `desktop-{name}-{theme}.png`
    /// where screenshots are wanted.
    pub(super) fn shoot(&mut self, name: &str, width: u32, height: u32) {
        for theme in [Theme::Dark, Theme::Light] {
            self.app.global::<Settings>().set_theme(theme);
            let pixels = self.settle(width, height);
            assert_eq!(
                self.app.global::<Tokens>().get_light(),
                theme == Theme::Light
            );
            let ground = pixels[0];
            let other = pixels.iter().filter(|p| **p != ground).count();
            assert!(
                other > pixels.len() / 100,
                "{name}: hardly anything but the ground ({other} pixels)"
            );
            if let Some(dir) = &self.shots {
                let theme = if theme == Theme::Light {
                    "light"
                } else {
                    "dark"
                };
                let bytes: Vec<u8> = pixels.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
                std::fs::create_dir_all(dir).expect("screenshot folder");
                image::save_buffer(
                    dir.join(format!("desktop-{name}-{theme}.png")),
                    &bytes,
                    width,
                    height,
                    image::ColorType::Rgb8,
                )
                .expect("screenshot");
            }
        }
    }
}

/// A player started for a test: its window, its local library, its configuration file, and its files in a folder
/// of its own, which goes when the test ends.
pub(super) struct Fixture {
    pub(super) screen: Screen,
    pub(super) ui: App,
    pub(super) library: Arc<LocalLibrary>,
    pub(super) config_path: PathBuf,
    /// The repository's `testdata`.
    pub(super) testdata: PathBuf,
    /// The runtime the player's threads use, for the test's own servers.
    pub(super) rt: tokio::runtime::Handle,
    /// Last, so that the player has ended before its files go.
    pub(super) dir: tempfile::TempDir,
}

/// Start the player with the configuration `configure` makes in the test's folder, the engine `speed` times faster
/// than real time on a null output, and run `test` with it. Pictures are saved where `INFRASONIC_SCREENSHOTS` says
/// if `shots`.
pub(super) fn start(
    speed: f64,
    shots: bool,
    configure: impl FnOnce(&Path, &Path) -> Config,
    test: impl FnOnce(&mut Fixture),
) {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let clock = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(Headless(window.clone(), Rc::clone(&clock))))
        .expect("platform");
    let app = App::new().expect("window");
    desktop::select_language(infrasonic_core::settings::Language::En);
    app.show().expect("show");

    let rt = tokio::runtime::Runtime::new().expect("runtime");
    let _rt = rt.enter();
    let dir = tempfile::tempdir().expect("temp dir");
    let testdata = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .canonicalize()
        .expect("test data");
    let config = configure(dir.path(), &testdata);
    let library = crate::local_library(&dir.path().join("local")).expect("library");
    let output: desktop::Output = Box::new(move || {
        Box::new(NullOutputFactory::new(
            OutputSpec {
                sample_rate: 48_000,
                channels: 2,
            },
            speed,
        ))
    });
    let (to, from) = tokio::sync::mpsc::unbounded_channel();
    let config_path = dir.path().join("config.toml");
    let desktop = Desktop::new(
        &app,
        Arc::clone(&library),
        output,
        &Paths {
            config_file: config_path.clone(),
            cache_dir: dir.path().join("cache"),
            data_dir: dir.path().join("data"),
            log_file: dir.path().join("infrasonic.log"),
        },
        config,
        config_path.clone(),
        to,
    );
    desktop.borrow_mut().keyring = false;
    // As the app starts it: the session, the player's lists (speeds, sleep times) and the sidebar; the local library
    // alone, as no server is chosen.
    desktop.borrow_mut().start(None);
    let ui = app.clone_strong();
    let mut fixture = Fixture {
        screen: Screen {
            window,
            clock,
            app,
            desktop,
            from,
            shots: if shots {
                std::env::var_os("INFRASONIC_SCREENSHOTS").map(PathBuf::from)
            } else {
                None
            },
        },
        ui,
        library,
        config_path,
        testdata,
        rt: rt.handle().clone(),
        dir,
    };
    test(&mut fixture);
}

/// The player with the test music: the library read from `testdata/music` and a copy of `testdata/local` (the tag
/// editor writes into the files) once its scan has ended, and the window settled at 1280 × 800 on the album grid.
pub(super) fn with_test_music(test: impl FnOnce(&mut Fixture)) {
    start(
        1.0,
        true,
        |dir, testdata| {
            let mut config = Config::default();
            let local = dir.join("files/local");
            copy_dir(&testdata.join("local"), &local);
            config.local.folders = vec![testdata.join("music"), local];
            config
        },
        |fixture| {
            fixture.screen.desktop.borrow_mut().scan();
            // The scan runs on a thread of its own: on a slow runner it can stay quiet longer than one settle
            // waits, and the library would still be empty.
            let ui = fixture.ui.clone_strong();
            fixture.screen.until("the library scanned", || {
                !ui.global::<Settings>().get_scanning()
            });
            test(fixture);
        },
    );
}

/// The song most pictures show in the player bar: the second of the album with a cover.
pub(super) struct Waves {
    pub(super) album: ss::Album,
    pub(super) song: ss::Child,
    /// Paused at 1.6 of 4 s, the volume at 80.
    pub(super) playing: Snapshot,
}

impl Fixture {
    /// Show the second song of "Waves" in the player bar, paused; with the album as the queue if `queued`.
    pub(super) fn waves(&mut self, queued: bool) -> Waves {
        let album = album_named(&self.library, "Waves");
        let songs = album.song.clone();
        let song = songs[1].clone();
        let mut playing = Snapshot {
            state: PlayState::Paused,
            current: Some(QueueEntry {
                uid: 1,
                track: infrasonic_core::track_from_child(&song),
            }),
            current_index: Some(1),
            position: 1.6,
            duration: Some(4.0),
            volume: 80,
            ..Snapshot::default()
        };
        if queued {
            playing.queue = Arc::new(
                songs
                    .iter()
                    .enumerate()
                    .map(|(i, s)| QueueEntry {
                        uid: i as u64,
                        track: infrasonic_core::track_from_child(s),
                    })
                    .collect(),
            );
        }
        self.screen.desktop.borrow_mut().follow(&playing);
        Waves {
            album,
            song,
            playing,
        }
    }
}

/// The album `name` of the test music with its songs.
pub(super) fn album_named(library: &LocalLibrary, name: &str) -> ss::Album {
    let albums = library.albums(infrasonic_core::local::Order::Name);
    let album = albums.iter().find(|a| a.name == name).expect(name);
    library.album(&album.id).expect(name)
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("folder");
    for e in std::fs::read_dir(from).expect("test data").flatten() {
        let target = to.join(e.file_name());
        if e.path().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).expect("copy");
        }
    }
}

/// The servers `scripts/e2e-servers.sh` started, by name.
pub(super) fn e2e_servers() -> Vec<(String, String)> {
    std::env::var("INFRASONIC_E2E_SERVERS")
        .unwrap_or_default()
        .split(';')
        .filter_map(|s| s.split_once('='))
        .map(|(n, u)| (n.to_string(), u.to_string()))
        .collect()
}

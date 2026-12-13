// SPDX-License-Identifier: GPL-3.0-only
//! Music visualizer: MilkDrop presets rendered by the [Lactea](https://github.com/FionaPreroll/lactea) engine from
//! the audio infrasonic plays.
//!
//! The samples come from the playback engine's [`Scope`] (no microphone, no screen capture), so the picture follows
//! exactly what is heard. A [`Visualizer`] renders on a thread of its own into a window the host hands over with
//! [`Visualizer::attach`] (an Android `Surface`), and stops when it is detached. In the browser it renders with
//! WebGPU into a canvas ([`Visualizer::attach_canvas`]), a frame whenever the host calls [`Visualizer::frame`].
//! Presets are read from collections ([`Visualizer::set_collections`]): directories or ZIP archives with the starter
//! presets, the full collection and the user's own.
//!
//! Beside the presets stand two scenes of the visualizer's own: an oscilloscope and a spectrum waterfall
//! ([`OscilloscopeSettings`], [`WaterfallSettings`]). Which of them all it plays, in which order, and which ones it
//! leaves out, the host says with an [`Order`].
//!
//! Presets are code. The Lactea fork bounds what one can do (nesting depth, expression loops and memory, shader
//! loops, image decodes); [`Limits::phone`] tightens those bounds for phones, and a preset that fails to load or
//! exceeds them is skipped.

pub mod archive;
mod auto;
#[cfg(not(target_arch = "wasm32"))]
pub mod bench;
mod builtin;
pub mod bundle;
#[cfg(not(target_arch = "wasm32"))]
mod gate;
pub mod library;
mod order;
pub mod performance;
mod playlist;
mod render;
mod scenes;

use std::path::PathBuf;
use std::sync::Arc;

pub use archive::{Archive, ReadAt};
pub use auto::{AutoMemory, RENDERER, Remembered};
pub use builtin::{OSCILLOSCOPE, WATERFALL, cover_colours};
use crossbeam_channel::Sender;
use infrasonic_engine::scope::Scope;
pub use order::Order;
use parking_lot::Mutex;
pub use performance::PresetPerformance;
pub use playlist::{Collections, preset_name};
pub use scenes::scenes;

/// How the visualizer renders.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Frames per second; the display's own rate caps it. 0: Auto, the frame rate and the resolution each preset runs
    /// at on this device ([`AutoMemory`]).
    pub fps: u32,
    /// The display's refresh rate, for Auto; 0 if unknown.
    pub display_hz: f32,
    /// Seconds a preset stays before the next one blends in; 0 = until changed by hand.
    pub preset_seconds: f32,
    /// Seconds the blend into the next preset takes; 0 cuts.
    pub transition_seconds: f32,
    /// Milliseconds the picture waits for the sound, up to [`MAX_DELAY_MS`]: over Bluetooth it is heard 150 to 300
    /// ms after it is played.
    pub delay_ms: u32,
    pub oscilloscope: OscilloscopeSettings,
    pub waterfall: WaterfallSettings,
    /// The longest side of the preset's picture in pixels, scaled up to the window; 0: the window's.
    pub max_side: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fps: 30,
            display_hz: 0.0,
            preset_seconds: 30.0,
            transition_seconds: 2.5,
            delay_ms: 0,
            oscilloscope: OscilloscopeSettings::default(),
            waterfall: WaterfallSettings::default(),
            max_side: 0,
        }
    }
}

/// The longest file of Auto's memory read ([`Visualizer::keep_auto_memory`]).
#[cfg(not(target_arch = "wasm32"))]
const MAX_MEMORY_FILE: u64 = 4 << 20;

/// The longest [`Settings::delay_ms`].
pub const MAX_DELAY_MS: u32 = 1000;

/// The longest latency a host can report ([`Visualizer::set_latency`]).
pub const MAX_LATENCY_MS: u32 = 2000;

/// Colours of the oscilloscope and the waterfall, from quiet (dark) to loud (bright).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Scheme {
    /// Green, like a cathode-ray oscilloscope.
    Phosphor,
    Amber,
    /// Black over blue to white.
    Ice,
    /// Black over red and yellow to white.
    Fire,
    Magma,
    /// Readable with colour blindness too.
    Viridis,
    Rainbow,
    Gray,
    /// From two colours of the cover that plays.
    Cover {
        dark: [u8; 3],
        bright: [u8; 3],
    },
}

/// What the oscilloscope shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ScopeView {
    /// The middle of both channels.
    Wave,
    /// The left channel above the right one.
    Stereo,
    /// Left against right (Lissajous): mono is an upright line, the wider the stereo the rounder.
    Xy,
}

/// How long the oscilloscope's trace glows after.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Afterglow {
    Off,
    Short,
    Long,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct OscilloscopeSettings {
    pub view: ScopeView,
    pub afterglow: Afterglow,
    pub grid: bool,
    /// A thicker trace.
    pub bold: bool,
    pub scheme: Scheme,
}

impl Default for OscilloscopeSettings {
    fn default() -> Self {
        Self {
            view: ScopeView::Wave,
            afterglow: Afterglow::Short,
            grid: false,
            bold: false,
            scheme: Scheme::Phosphor,
        }
    }
}

/// The spectrum waterfall: frequency across, time running down (on a wide window, from right to left).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct WaterfallSettings {
    /// Seconds the window shows (1–60).
    pub seconds: f32,
    pub scheme: Scheme,
}

impl Default for WaterfallSettings {
    fn default() -> Self {
        Self {
            seconds: 10.0,
            scheme: Scheme::Magma,
        }
    }
}

/// Bounds on what a preset may use; see the Lactea fork's `docs/security.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// `loop()` / `while()` iterations per frame.
    pub loop_budget: u64,
    /// Expression memory per preset, in bytes.
    pub memory_budget: usize,
    /// Loop iterations per shader invocation (one pixel).
    pub shader_loop_budget: u32,
    /// Bytes one texture decode may allocate.
    pub texture_bytes: u64,
}

impl Limits {
    /// For phones: about 70 times what the busiest preset of the Cream of the Crop collection runs in a frame, four
    /// times the most expression memory one holds, and textures up to 4096 x 4096 (the collection's are far
    /// smaller). The preset bundles are curated against the same loop and memory limits.
    pub const fn phone() -> Self {
        Self {
            loop_budget: 1 << 20,
            memory_budget: 32 << 20,
            shader_loop_budget: 4096,
            texture_bytes: 64 << 20,
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self::phone()
    }
}

/// What the render thread and the host share.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    pub(crate) collections: Collections,
    pub(crate) settings: Settings,
    pub(crate) limits: Limits,
    pub(crate) sequence: order::Sequence,
    /// Bumped on every change of the fields above; the render thread picks changes up between frames.
    pub(crate) generation: u64,
    /// No change of preset after [`Settings::preset_seconds`].
    pub(crate) held: bool,
    /// Id of the preset on screen.
    pub(crate) current: Option<String>,
    /// Frames presented per second, over the last second; 0 while nothing renders.
    pub(crate) fps: f32,
    /// How each preset ran.
    pub(crate) performance: performance::Performance,
    /// Why the last attach could not render, if it could not.
    pub(crate) error: Option<String>,
    /// What Auto found on this device.
    pub(crate) auto: AutoMemory,
    /// Auto's benchmark runs.
    pub(crate) benchmarking: bool,
    /// How the preset on screen renders.
    pub(crate) rendering: Option<Rendering>,
    /// How much later than the scope gets it the audio is heard ([`Visualizer::set_latency`]).
    pub(crate) latency_ms: u32,
    /// Bumped on every attach and detach: only the render thread of the current attach reports here, not one that
    /// outlived its detach (see [`DETACH_WAIT`]).
    pub(crate) session: u64,
    /// The picture under the preset's ([`Visualizer::set_backdrop`]), a picture over that ([`Visualizer::set_cover`])
    /// where it lies, how opaque the preset's picture is over them, and where in a backdrop wider than the window
    /// the window looks ([`Visualizer::set_scroll`]).
    pub(crate) backdrop: Option<Arc<Image>>,
    pub(crate) cover: Option<(Arc<Image>, [f32; 4])>,
    pub(crate) opacity: f32,
    pub(crate) scroll: f32,
    /// Bumped on every new backdrop or cover.
    pub(crate) backdrop_version: u64,
}

/// A picture for [`Visualizer::set_backdrop`] or [`Visualizer::set_cover`]: `width` x `height` pixels, RGBA by rows
/// (the cover's with premultiplied alpha).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The longest side of an [`Image`]; every graphics device that runs the visualizer has textures this large.
pub const MAX_BACKDROP_SIDE: u32 = 4096;

/// Whether the pixels of `image` fit its size, and the size the limit; `what` it is for the log if not.
fn fits(image: &Image, what: &str) -> bool {
    let fits = (1..=MAX_BACKDROP_SIDE).contains(&image.width)
        && (1..=MAX_BACKDROP_SIDE).contains(&image.height)
        && image.rgba.len() as u64 == u64::from(image.width) * u64::from(image.height) * 4;
    if !fits {
        tracing::warn!(
            "visualizer: a {what} of {} x {} pixels left out",
            image.width,
            image.height
        );
    }
    fits
}

/// How the visualizer renders the preset on screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rendering {
    /// Frames per second asked for (the display's rate caps them).
    pub fps: f32,
    /// The picture's size; the display scales it up to the window.
    pub width: u32,
    pub height: u32,
    /// Auto chose them.
    pub auto: bool,
}

/// Requests to the render thread.
#[derive(Debug)]
pub(crate) enum Request {
    Resize(u32, u32),
    Next,
    Previous,
    Show(String),
    /// The audio the scope holds will not be heard.
    Flush,
    /// The backdrop changed: a still picture is drawn anew.
    Redraw,
    /// Ends the render thread (in the browser, the host drops the renderer instead).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Stop,
}

/// The visualizer of one playback engine. Cheap to share; methods return at once.
#[derive(Debug)]
pub struct Visualizer {
    scope: Arc<Scope>,
    shared: Arc<Mutex<Shared>>,
    running: Mutex<Option<Running>>,
    /// The preset is held because the song playing has one ([`Self::song_playing`]).
    held_for_song: Mutex<bool>,
    /// The file that keeps Auto's memory, and the memory as it was last read or written.
    #[cfg(not(target_arch = "wasm32"))]
    kept: Mutex<Option<(PathBuf, AutoMemory)>>,
    #[cfg(not(target_arch = "wasm32"))]
    gate: Arc<gate::Gate>,
}

#[derive(Debug)]
struct Running {
    requests: Sender<Request>,
    #[cfg(not(target_arch = "wasm32"))]
    thread: std::thread::JoinHandle<()>,
    /// Disconnects when the render thread ends (its sender is dropped, on a panic too).
    #[cfg(not(target_arch = "wasm32"))]
    done: crossbeam_channel::Receiver<()>,
    /// The renderer the host drives frame by frame, once its device is open.
    #[cfg(target_arch = "wasm32")]
    runner: Option<render::Runner>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Running {
    /// Stop the render thread; wait for it at most [`DETACH_WAIT`].
    fn stop(self) {
        use crossbeam_channel::RecvTimeoutError;
        let _ = self.requests.send(Request::Stop);
        match self.done.recv_timeout(DETACH_WAIT) {
            Err(RecvTimeoutError::Disconnected) | Ok(()) => {
                if self.thread.join().is_err() {
                    tracing::error!("visualizer thread panicked");
                }
            }
            // Left to stop on its own: it holds its own window reference and no longer reports.
            Err(RecvTimeoutError::Timeout) => {
                tracing::warn!(
                    "visualizer thread still busy after {DETACH_WAIT:?}; it stops on its own"
                )
            }
        }
    }
}

/// Stack of the render thread. Lactea's limits keep preset loading and evaluation within 1 MiB; the rest is margin
/// for the GPU driver.
#[cfg(not(target_arch = "wasm32"))]
const RENDER_STACK: usize = 8 << 20;

/// How long [`Visualizer::detach`] waits for the render thread. Android calls it on the main thread right before the
/// Surface goes away, and a thread blocked in the driver (waiting for a buffer of that very Surface) only comes free
/// once it has gone: waiting longer would freeze the app. A thread that is still running afterwards keeps its own
/// reference to the window, finds the Surface abandoned (an error, not undefined behaviour) and stops at its next
/// frame.
#[cfg(not(target_arch = "wasm32"))]
const DETACH_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

impl Visualizer {
    /// A visualizer fed from `scope` (see [`infrasonic_engine::scope::ScopedOutputFactory`]).
    pub fn new(scope: Arc<Scope>) -> Self {
        Self {
            scope,
            shared: Arc::default(),
            running: Mutex::new(None),
            held_for_song: Mutex::new(false),
            #[cfg(not(target_arch = "wasm32"))]
            kept: Mutex::new(None),
            #[cfg(not(target_arch = "wasm32"))]
            gate: Arc::default(),
        }
    }

    /// Read presets (and their textures) from these collections.
    pub fn set_collections(&self, collections: Collections) {
        let mut guard = self.shared.lock();
        let s = &mut *guard;
        s.collections = collections;
        s.sequence.update(&s.collections);
        s.generation += 1;
    }

    /// Play the presets of `order`. A preset on screen that it skips makes way for the next one.
    pub fn set_order(&self, order: Order) {
        let mut guard = self.shared.lock();
        let s = &mut *guard;
        let shown = s.sequence.current().is_some();
        s.sequence.set_order(order, &s.collections);
        if shown && s.sequence.current().is_none() {
            s.held = false;
        }
        s.generation += 1;
    }

    pub fn set_settings(&self, settings: Settings) {
        let mut s = self.shared.lock();
        s.settings = settings;
        s.generation += 1;
    }

    pub fn set_limits(&self, limits: Limits) {
        let mut s = self.shared.lock();
        s.limits = limits;
        s.generation += 1;
    }

    /// How much later than the scope gets it the audio is heard, in milliseconds (up to [`MAX_LATENCY_MS`]): the
    /// web player's worker takes the audio ahead of the browser playing it. The picture waits for it, besides
    /// [`Settings::delay_ms`].
    pub fn set_latency(&self, ms: u32) {
        self.shared.lock().latency_ms = ms.min(MAX_LATENCY_MS);
    }

    /// Draw `backdrop` under the preset's picture (`None`: nothing, the preset's picture alone), as a live wallpaper
    /// does with its image: as high as the window, and as wide, or wider for [`Self::set_scroll`]. Over a backdrop
    /// the preset's dark parts let it show through. A backdrop whose pixels do not fit its size, or larger than
    /// [`MAX_BACKDROP_SIDE`], is left out.
    pub fn set_backdrop(&self, backdrop: Option<Image>) {
        let backdrop = backdrop.filter(|b| fits(b, "backdrop"));
        {
            let mut s = self.shared.lock();
            s.backdrop = backdrop.map(Arc::new);
            s.backdrop_version += 1;
        }
        self.request(Request::Redraw);
    }

    /// Lay `cover` over the backdrop, stretched over the part of the window from `left`, `top` to `right`, `bottom`
    /// (fractions of its width and height), where the window stays when the backdrop scrolls. Its alpha lets the
    /// backdrop through; it is left out as [`Self::set_backdrop`] says, and without a backdrop.
    pub fn set_cover(&self, cover: Option<Image>, [left, top, right, bottom]: [f32; 4]) {
        let place = [left, top, right, bottom].map(|f| {
            if f.is_finite() {
                f.clamp(0.0, 1.0)
            } else {
                0.0
            }
        });
        let cover = cover.filter(|c| fits(c, "cover"));
        {
            let mut s = self.shared.lock();
            s.cover = cover.map(|c| (Arc::new(c), place));
            s.backdrop_version += 1;
        }
        self.request(Request::Redraw);
    }

    /// How opaque the preset's picture is over the backdrop, 0 to 1; without a backdrop it is always opaque. The host
    /// may change it every frame, to blend the picture in or out.
    pub fn set_opacity(&self, opacity: f32) {
        self.shared.lock().opacity = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
    }

    /// Where the window looks in a backdrop wider than itself: 0 its left edge, 1 its right edge. A live wallpaper
    /// follows the home screen's pages with it (parallax).
    pub fn set_scroll(&self, scroll: f32) {
        self.shared.lock().scroll = if scroll.is_finite() {
            scroll.clamp(0.0, 1.0)
        } else {
            0.5
        };
        self.request(Request::Redraw);
    }

    /// The audio the scope got so far will not be heard (the host dropped it, for a seek): the picture forgets it.
    pub fn flush(&self) {
        self.request(Request::Flush);
    }

    /// Start rendering into `window`, `width` x `height` pixels; a window attached before is detached first.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn attach<W>(&self, window: W, width: u32, height: u32)
    where
        W: wgpu::rwh::HasWindowHandle
            + wgpu::rwh::HasDisplayHandle
            + std::fmt::Debug
            + Send
            + Sync
            + 'static,
    {
        self.start(false, move || render::Gpu::window(window, width, height));
    }

    /// Start rendering into textures of `width` x `height` pixels on `device` and `queue`, a host's that draws them
    /// in its own window (a UI toolkit on wgpu): `show` gets each frame once drawn, on the render thread. Textures
    /// attached before, or a window, are detached first.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn attach_textures(
        &self,
        device: wgpu::Device,
        queue: wgpu::Queue,
        width: u32,
        height: u32,
        show: impl FnMut(wgpu::Texture) + Send + 'static,
    ) {
        self.start(false, move || {
            render::Gpu::textures(device, queue, width, height, Box::new(show))
        });
    }

    /// Keep the render thread of [`Self::attach_textures`] off the graphics queue until [`Self::release_queue`],
    /// after waiting at most [`DETACH_WAIT`] for the frame it is drawing. The host holds it while it reconfigures its
    /// own surface on the device: wgpu waits for the queue to run empty there, and fails if another thread submits
    /// meanwhile.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn hold_queue(&self) {
        if !self.gate.close(DETACH_WAIT) {
            tracing::warn!("visualizer: still drawing after {DETACH_WAIT:?}");
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn release_queue(&self) {
        self.gate.open();
    }

    /// Draw only the backdrop into `window`, as a still picture: without presets and audio, and without a frame
    /// more until the backdrop or the size changes. A window attached before is detached first.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn attach_still<W>(&self, window: W, width: u32, height: u32)
    where
        W: wgpu::rwh::HasWindowHandle
            + wgpu::rwh::HasDisplayHandle
            + std::fmt::Debug
            + Send
            + Sync
            + 'static,
    {
        self.start(true, move || render::Gpu::window(window, width, height));
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start(
        &self,
        still: bool,
        open: impl FnOnce() -> Result<render::Gpu, String> + Send + 'static,
    ) {
        self.detach();
        let (tx, rx) = crossbeam_channel::unbounded();
        let (done_tx, done) = crossbeam_channel::bounded::<()>(0);
        let shared = Arc::clone(&self.shared);
        let scope = Arc::clone(&self.scope);
        let gate = Arc::clone(&self.gate);
        let session = {
            let mut s = shared.lock();
            s.session += 1;
            s.session
        };
        let spawned = std::thread::Builder::new()
            .name("infrasonic-visualizer".into())
            .stack_size(RENDER_STACK)
            .spawn(move || {
                let _done = done_tx;
                let report = Arc::clone(&shared);
                // wgpu panics on some driver and handle failures; that must end in an error the app shows, not in a
                // thread that is silently gone.
                let run = std::panic::AssertUnwindSafe(|| {
                    if still {
                        render::run_still(open, shared, rx)
                    } else {
                        render::run(open, scope, shared, session, rx, &gate)
                    }
                });
                if let Err(panic) = std::panic::catch_unwind(run) {
                    let why = panic
                        .downcast_ref::<&str>()
                        .map(|s| (*s).to_owned())
                        .or_else(|| panic.downcast_ref::<String>().cloned())
                        .unwrap_or_default();
                    let mut s = report.lock();
                    if s.session == session {
                        s.current = None;
                        s.error = Some(format!("the renderer failed: {why}"));
                    }
                }
            });
        match spawned {
            Ok(thread) => {
                *self.running.lock() = Some(Running {
                    requests: tx,
                    thread,
                    done,
                })
            }
            Err(e) => {
                self.shared.lock().error = Some(format!("cannot start the render thread: {e}"))
            }
        }
    }

    /// The window changed its size.
    pub fn resize(&self, width: u32, height: u32) {
        self.request(Request::Resize(width, height));
    }

    /// Start rendering into `canvas`, an `OffscreenCanvas` the page handed to the worker this runs in, `width` x
    /// `height` pixels; a canvas attached before is detached first. Rendering starts once the graphics device is open;
    /// [`Self::error`] says why if it does not.
    #[cfg(target_arch = "wasm32")]
    pub async fn attach_canvas(&self, canvas: web_sys::OffscreenCanvas, width: u32, height: u32) {
        self.detach();
        let (tx, rx) = crossbeam_channel::unbounded();
        let session = {
            let mut s = self.shared.lock();
            s.session += 1;
            s.session
        };
        *self.running.lock() = Some(Running {
            requests: tx,
            runner: None,
        });
        render::starting(&self.shared, session);
        let opened = render::Gpu::canvas(canvas, width, height)
            .await
            .and_then(|gpu| render::Runner::new(gpu, &self.scope, &self.shared, session, rx));
        // Detached (or attached again) while the device opened: this one is no longer wanted.
        if self.shared.lock().session != session {
            return;
        }
        match opened {
            Ok(runner) => {
                if let Some(r) = self.running.lock().as_mut() {
                    r.runner = Some(runner);
                }
            }
            Err(e) => {
                *self.running.lock() = None;
                render::stopped(&self.shared, session, Err(e));
            }
        }
    }

    /// Render a frame into the attached canvas if one is due: the host calls it for every frame of the display
    /// (`requestAnimationFrame`).
    #[cfg(target_arch = "wasm32")]
    pub fn frame(&self) {
        let mut running = self.running.lock();
        let Some(runner) = running.as_mut().and_then(|r| r.runner.as_mut()) else {
            return;
        };
        let outcome = runner.turn(&self.shared);
        if !matches!(outcome, Ok(true)) {
            *running = None;
            let session = self.shared.lock().session;
            render::stopped(&self.shared, session, outcome.map(|_| ()));
        }
    }

    /// Stop rendering and let go of the window (natively, after waiting for the render thread a moment).
    pub fn detach(&self) {
        let running = self.running.lock().take();
        let Some(r) = running else { return };
        {
            // The renderer no longer reports, even if it ends only later.
            let mut s = self.shared.lock();
            s.session += 1;
            s.current = None;
            s.fps = 0.0;
            s.rendering = None;
            s.benchmarking = false;
            s.performance.end_showing();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            r.stop();
            self.save_auto_memory();
        }
        // In the browser the renderer and its surface go with it.
        #[cfg(target_arch = "wasm32")]
        drop(r);
    }

    /// Blend to the next preset of the [`Order`].
    pub fn next(&self) {
        self.choose(Request::Next);
    }

    /// Back to the preset before.
    pub fn previous(&self) {
        self.choose(Request::Previous);
    }

    /// Blend to preset `id`, whether the order holds it or not; the order goes on after it. Before an attach, the
    /// next attach starts with it.
    pub fn show(&self, id: &str) {
        if self.running.lock().is_some() {
            self.choose(Request::Show(id.to_owned()));
            return;
        }
        let mut guard = self.shared.lock();
        let s = &mut *guard;
        s.held = false;
        s.sequence.show(id, &s.collections);
    }

    /// Keep the preset on screen, or no longer: held, it stays until another one is chosen ([`Self::next`],
    /// [`Self::previous`], [`Self::show`]).
    pub fn hold(&self, on: bool) {
        self.shared.lock().held = on;
    }

    pub fn held(&self) -> bool {
        self.shared.lock().held
    }

    /// `song` plays, or the visualizer has just come up for it: the preset `library` gives it is
    /// shown and held while it plays. Otherwise a preset held for the song before is let go,
    /// and with `next` the next preset comes, unless one is held by hand.
    pub fn song_playing(&self, song: Option<&str>, library: &library::PresetLibrary, next: bool) {
        let mut for_song = self.held_for_song.lock();
        let preset = song
            .and_then(|s| library.songs.get(s))
            .filter(|id| !library.skipped.contains(*id) && self.presets().contains(id));
        if let Some(id) = preset {
            // A preset held by hand stays held when the song ends.
            *for_song = *for_song || !self.held();
            self.show(id);
            self.hold(true);
            return;
        }
        if std::mem::take(&mut *for_song) {
            self.hold(false);
        }
        if next && !self.held() {
            self.next();
        }
    }

    /// The user held the preset or let it go: that stays as it is when the song ends.
    pub fn held_by_hand(&self) {
        *self.held_for_song.lock() = false;
    }

    /// Id of the preset on screen (see [`Order`]).
    pub fn current_preset(&self) -> Option<String> {
        self.shared.lock().current.clone()
    }

    /// Ids of all presets: those of the collections, sorted, and the scenes.
    pub fn presets(&self) -> Vec<String> {
        let s = self.shared.lock();
        s.collections
            .ids()
            .chain([builtin::OSCILLOSCOPE, builtin::WATERFALL])
            .map(str::to_owned)
            .collect()
    }

    /// Frames presented per second, over the last second; 0 while nothing renders.
    pub fn fps(&self) -> f32 {
        self.shared.lock().fps
    }

    /// How each preset ran so far (see [`performance::table`]).
    pub fn performance(&self) -> Vec<PresetPerformance> {
        self.shared.lock().performance.all()
    }

    /// Why rendering stopped or could not start, if it did.
    pub fn error(&self) -> Option<String> {
        self.shared.lock().error.clone()
    }

    /// How the preset on screen renders; `None` while nothing renders.
    pub fn rendering(&self) -> Option<Rendering> {
        self.shared.lock().rendering
    }

    /// What Auto found on this device so far, for the host to keep.
    pub fn auto_memory(&self) -> AutoMemory {
        self.shared.lock().auto.clone()
    }

    /// What Auto found before, as [`Self::auto_memory`] gave it.
    pub fn set_auto_memory(&self, memory: AutoMemory) {
        let mut s = self.shared.lock();
        s.auto = memory;
        s.generation += 1;
    }

    /// Keep Auto's memory in the file at `path`: read it now, and write it on every detach that follows a change.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn keep_auto_memory(&self, path: PathBuf) {
        use std::io::Read;
        let mut json = String::new();
        if let Ok(f) = std::fs::File::open(&path) {
            // a few hundred kB for the most presets it keeps
            let _ = f.take(MAX_MEMORY_FILE).read_to_string(&mut json);
        }
        let memory = AutoMemory::from_json(&json);
        self.set_auto_memory(memory.clone());
        *self.kept.lock() = Some((path, memory));
    }

    /// Write Auto's memory to its file if it changed.
    #[cfg(not(target_arch = "wasm32"))]
    fn save_auto_memory(&self) {
        let mut kept = self.kept.lock();
        let Some((path, saved)) = kept.as_mut() else {
            return;
        };
        let memory = self.auto_memory();
        if memory == *saved {
            return;
        }
        let part = path.with_extension("part");
        let written =
            std::fs::write(&part, memory.to_json()).and_then(|()| std::fs::rename(&part, &*path));
        match written {
            Ok(()) => *saved = memory,
            Err(e) => tracing::warn!("cannot keep {}: {e}", path.display()),
        }
    }

    /// For the error report: how the visualizer renders now, and what Auto knows of this device.
    pub fn summary(&self) -> String {
        let s = self.shared.lock();
        let now = s.rendering.map_or_else(
            || "not rendering".to_owned(),
            |r| {
                let by = if r.auto { " (Auto)" } else { "" };
                format!("{:.0} fps at {}x{}{by}", r.fps, r.width, r.height)
            },
        );
        let start = s.auto.start.map_or_else(
            || "not measured".to_owned(),
            |i| auto::describe(s.settings.display_hz, usize::from(i)),
        );
        format!(
            "now {now}; Auto on {}: {} presets remembered ({} too slow, passed over), new ones start at {start}",
            s.auto.device,
            s.auto.presets.len(),
            s.auto.slow().count()
        )
    }

    /// Forget what Auto found and measure this device anew.
    pub fn remeasure(&self) {
        self.set_auto_memory(AutoMemory::default());
    }

    /// Auto measures this device: the host may say so.
    pub fn benchmarking(&self) -> bool {
        self.shared.lock().benchmarking
    }

    /// A preset chosen ends holding.
    fn choose(&self, r: Request) {
        self.shared.lock().held = false;
        self.request(r);
    }

    fn request(&self, r: Request) {
        if let Some(running) = self.running.lock().as_ref() {
            let _ = running.requests.send(r);
        }
    }
}

impl Drop for Visualizer {
    fn drop(&mut self) {
        self.detach();
    }
}

/// The colour table of `scheme`: 256 RGBA colours from quiet to loud, for showing the scheme.
pub fn scheme_colours(scheme: Scheme) -> Vec<u8> {
    builtin::colours(scheme)
}

/// A collection directory: `presets/` with `.milk` files (in subfolders too) and an optional `textures/`.
pub fn collection_dirs(root: impl Into<PathBuf>) -> (PathBuf, PathBuf) {
    let root = root.into();
    (root.join("presets"), root.join("textures"))
}

/// Rendering without a window, for the tests: on lavapipe on Linux, skipped where there is no adapter.
#[cfg(test)]
pub(crate) mod testing {
    /// A headless device, or `None` (no adapter: the test is skipped).
    pub(crate) fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::default();
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .ok()?;
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
    }

    /// A picture of `width` x `height` pixels to render into.
    pub(crate) fn picture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    /// The pixels of `texture` (from [`picture`]), RGBA by rows.
    pub(crate) fn pixels(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
    ) -> Vec<[u8; 4]> {
        let (w, h) = (texture.width(), texture.height());
        let row = (w * 4).div_ceil(256) * 256;
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        queue.submit(Some(enc.finish()));
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let data = buf.slice(..).get_mapped_range().expect("mapped");
        data.chunks(row as usize)
            .flat_map(|r| {
                r[..(w * 4) as usize]
                    .chunks(4)
                    .map(|p| [p[0], p[1], p[2], p[3]])
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    use std::time::Duration;

    use crossbeam_channel::Receiver;
    use wgpu::rwh::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle};

    use super::*;

    /// A window whose first handle request blocks until the test lets it go, like a driver waiting for a buffer,
    /// and then fails. `gone` tells when the render thread has dropped it, that is, ended.
    #[derive(Debug)]
    struct Stuck {
        release: Receiver<()>,
        blocked: AtomicBool,
        gone: Arc<AtomicBool>,
    }

    impl Stuck {
        /// The window, the sender that lets it go (dropping it does) and its `gone` flag.
        fn new() -> (Self, Sender<()>, Arc<AtomicBool>) {
            let (tx, release) = crossbeam_channel::bounded(0);
            let gone = Arc::new(AtomicBool::new(false));
            let window = Self {
                release,
                blocked: AtomicBool::new(false),
                gone: Arc::clone(&gone),
            };
            (window, tx, gone)
        }

        fn block(&self) -> HandleError {
            if !self.blocked.swap(true, Ordering::AcqRel) {
                let _ = self.release.recv();
            }
            HandleError::Unavailable
        }
    }

    impl Drop for Stuck {
        fn drop(&mut self) {
            self.gone.store(true, Ordering::Release);
        }
    }

    impl HasWindowHandle for Stuck {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            Err(self.block())
        }
    }

    impl HasDisplayHandle for Stuck {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Err(self.block())
        }
    }

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_backdrop_that_does_not_fit_its_size_is_left_out() {
        let v = Visualizer::new(Scope::new());
        let backdrop = |width, height, len| Image {
            width,
            height,
            rgba: vec![0; len],
        };
        v.set_backdrop(Some(backdrop(2, 1, 8)));
        assert!(v.shared.lock().backdrop.is_some());
        for wrong in [
            backdrop(2, 1, 7),
            backdrop(0, 0, 0),
            backdrop(
                MAX_BACKDROP_SIDE + 1,
                1,
                (MAX_BACKDROP_SIDE as usize + 1) * 4,
            ),
        ] {
            v.set_backdrop(Some(wrong));
            assert!(v.shared.lock().backdrop.is_none());
        }
        v.set_opacity(1.5);
        assert_eq!(v.shared.lock().opacity, 1.0);
        v.set_opacity(f32::NAN);
        assert_eq!(v.shared.lock().opacity, 1.0);
        v.set_opacity(-1.0);
        assert_eq!(v.shared.lock().opacity, 0.0);
    }

    #[test]
    fn holding_ends_when_a_preset_is_chosen_or_the_held_one_is_skipped() {
        let v = Visualizer::new(Scope::new());
        v.set_collections(Collections::of(&["A/1.milk", "A/2.milk"]));
        assert_eq!(v.presets().len(), 4);
        v.hold(true);
        v.next();
        assert!(!v.held());
        let shown = v.shared.lock().sequence.next().expect("a preset");
        v.hold(true);
        v.set_order(Order {
            skipped: vec!["A/1.milk".into()],
            ..Order::default()
        });
        assert_eq!(v.held(), shown != "A/1.milk");
    }

    #[test]
    fn auto_s_memory_is_kept_in_its_file() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = dir.path().join("auto.json");
        let v = Visualizer::new(Scope::new());
        v.keep_auto_memory(path.clone());
        assert_eq!(v.auto_memory(), AutoMemory::default());
        v.save_auto_memory();
        assert!(!path.exists(), "nothing changed, nothing written");
        let mut m = AutoMemory {
            device: "Mali-G52 (Gl)".into(),
            start: Some(2),
            ..AutoMemory::default()
        };
        m.presets.insert(
            "A/1.milk".into(),
            Remembered {
                level: 3,
                best: 1,
                slow: true,
            },
        );
        v.set_auto_memory(m.clone());
        v.save_auto_memory();
        let again = Visualizer::new(Scope::new());
        again.keep_auto_memory(path);
        assert_eq!(again.auto_memory(), m);
        assert!(again.summary().contains(
            "1 presets remembered (1 too slow, passed over), new ones start at 30 fps, 1280 px"
        ));
        again.remeasure();
        assert_eq!(again.auto_memory(), AutoMemory::default());
    }

    /// A host's device (a UI toolkit's) gets the frames as textures of the size asked for, a few in turn, and new
    /// ones after a resize.
    #[test]
    fn frames_go_to_the_host_as_textures_on_its_device() {
        let Some((device, queue)) = crate::testing::device() else {
            eprintln!("SKIP: no wgpu adapter");
            return;
        };
        let v = Visualizer::new(Scope::new());
        let (tx, frames) = crossbeam_channel::unbounded();
        v.attach_textures(device, queue, 64, 48, move |t| {
            let _ = tx.send(t);
        });
        let next = || {
            frames
                .recv_timeout(Duration::from_secs(30))
                .expect("a frame")
        };
        let first: Vec<wgpu::Texture> = (0..4).map(|_| next()).collect();
        assert!(first.iter().all(|t| (t.width(), t.height()) == (64, 48)));
        assert!(
            first
                .iter()
                .all(|t| t.usage().contains(wgpu::TextureUsages::TEXTURE_BINDING))
        );
        // drawn in turn: not one texture for all frames, and the fourth is the first again
        assert_ne!(first[0], first[1]);
        assert_eq!(first[0], first[3]);
        v.resize(32, 24);
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let t = next();
            if t.width() == 32 {
                assert_eq!(t.height(), 24);
                break;
            }
            assert!(Instant::now() < deadline, "no frame at the new size");
        }
        assert_eq!(v.error(), None);
        v.detach();
    }

    #[test]
    fn a_preset_shown_before_the_attach_is_the_first_one() {
        let v = Visualizer::new(Scope::new());
        v.set_collections(Collections::of(&["A/1.milk", "A/2.milk"]));
        v.hold(true);
        v.show("A/2.milk");
        assert!(!v.held());
        assert_eq!(v.shared.lock().sequence.current(), Some("A/2.milk"));
    }

    #[test]
    fn a_renderer_that_fails_leaves_its_preset_for_the_next_attach() {
        let v = Visualizer::new(Scope::new());
        v.set_collections(Collections::of(&["A/1.milk", "A/2.milk", "A/3.milk"]));
        v.set_order(Order {
            shuffle: false,
            ..Order::default()
        });
        v.show("A/2.milk");
        v.hold(true);
        let session = v.shared.lock().session;
        render::stopped(
            &v.shared,
            session,
            Err("the graphics device was lost".into()),
        );
        assert_eq!(v.error().as_deref(), Some("the graphics device was lost"));
        assert!(!v.held());
        let mut s = v.shared.lock();
        assert_eq!(s.sequence.current(), None);
        assert_eq!(s.sequence.next().as_deref(), Some("A/3.milk"));
    }

    #[test]
    fn detach_does_not_wait_for_a_stuck_render_thread() {
        let v = Visualizer::new(Scope::new());
        let (window, release, gone) = Stuck::new();
        v.attach(window, 64, 64);
        v.detach();
        assert!(
            !gone.load(Ordering::Acquire),
            "detach returned only after the render thread ended"
        );
        // Once free, the thread fails, after its detach: that is no error of the visualizer.
        drop(release);
        wait_until("the render thread to end", || gone.load(Ordering::Acquire));
        assert_eq!(v.error(), None);
        // A window that fails at once is reported (as a failed surface, or as wgpu's panic about the missing display
        // handle, depending on the platform).
        let (window, release, _) = Stuck::new();
        drop(release);
        v.attach(window, 64, 64);
        wait_until("the error", || v.error().is_some());
        v.detach();
    }

    #[test]
    fn a_song_holds_its_preset_while_it_plays() {
        let v = Visualizer::new(Scope::new());
        let mut library = library::PresetLibrary::default();
        library.for_song("own", Some(OSCILLOSCOPE));
        library.for_song("gone", Some("no such preset"));
        v.song_playing(Some("own"), &library, true);
        assert!(v.held());
        v.song_playing(Some("other"), &library, false);
        assert!(!v.held(), "let go when a song without one starts");
        v.song_playing(Some("gone"), &library, false);
        assert!(!v.held(), "a preset that is not there is not held");
        // Held by hand before or while the song plays, it stays held after it.
        v.hold(true);
        v.song_playing(Some("own"), &library, false);
        v.song_playing(Some("other"), &library, false);
        assert!(v.held());
        v.hold(false);
        v.song_playing(Some("own"), &library, false);
        v.held_by_hand();
        v.song_playing(Some("other"), &library, false);
        assert!(v.held());
    }
}

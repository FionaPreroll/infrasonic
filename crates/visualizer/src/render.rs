// SPDX-License-Identifier: GPL-3.0-only
//! Rendering: a wgpu device on the attached window (or, in the browser, canvas), the Lactea engine, the presets of
//! the order and the audio from the scope.
//!
//! A [`Runner`] renders one frame per [`Runner::turn`]: natively a thread of its own calls it and sleeps between
//! frames ([`run`]), in the browser the host calls it for every frame of the display.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::Receiver;
use infrasonic_engine::output::OutputSpec;
use infrasonic_engine::scope::{Scope, ScopeReader};
use lactea::{Engine, EngineConfig, FrameClock, Transition};
use parking_lot::Mutex;
use web_time::Instant;

use crate::auto::{BENCHMARK_SECONDS, Benchmark, Governor, Move};
use crate::builtin::{Scene, Scenes};
#[cfg(not(target_arch = "wasm32"))]
use crate::gate::Gate;
use crate::performance::Span;
use crate::playlist::preset_name;
use crate::{Collections, Image, Limits, MAX_DELAY_MS, Rendering, Request, Settings, Shared};

/// Audio kept for the next frame at most; anything older is dropped (the reader fell behind, e.g. after a stall).
const MAX_PCM_SECONDS: f64 = 0.25;
/// Ring between the output callback and the renderer.
const SCOPE_SECONDS: f64 = 1.0;
/// Sample rate assumed until the first output stream is opened.
const DEFAULT_RATE: u32 = 48_000;
/// Presets tried in a row before a switch gives up (projectM's default is 3; broken presets are rare in the curated
/// collections).
const LOAD_RETRIES: u32 = 8;
/// How often the GPU's time for a frame is measured ([`GpuClock`]).
const GPU_SAMPLE_EVERY: Duration = Duration::from_secs(2);
/// After a load the preset's first second says nothing to Auto (the load's own frames, shaders compiled late).
const SETTLING: Duration = Duration::from_secs(1);
/// The longest the render thread waits for the GPU while measuring.
#[cfg(not(target_arch = "wasm32"))]
const GPU_WAIT: Duration = Duration::from_secs(1);

/// Run the visualizer on what `open` opens (a window, or textures a host shows) until it is stopped: on the render
/// thread.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn run(
    open: impl FnOnce() -> Result<Gpu, String>,
    scope: Arc<Scope>,
    shared: Arc<Mutex<Shared>>,
    session: u64,
    requests: Receiver<Request>,
    gate: &Gate,
) {
    starting(&shared, session);
    let result = {
        let _pass = gate.enter();
        open().and_then(|gpu| Runner::new(gpu, &scope, &shared, session, requests))
    };
    let outcome = result.and_then(|mut r| {
        loop {
            let more = {
                let _pass = gate.enter();
                r.turn(&shared)?
            };
            if !more {
                return Ok(());
            }
            let now = Instant::now();
            if r.next > now {
                std::thread::sleep(r.next - now);
            }
        }
    });
    stopped(&shared, session, outcome);
}

/// Draw only the backdrop into what `open` opens until it is stopped, a frame whenever the backdrop or the size
/// changes: on the render thread, which sleeps in between.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn run_still(
    open: impl FnOnce() -> Result<Gpu, String>,
    shared: Arc<Mutex<Shared>>,
    requests: Receiver<Request>,
) {
    use crossbeam_channel::RecvTimeoutError;
    /// How soon a frame the surface did not give is asked for again.
    const RETRY: Duration = Duration::from_millis(100);
    let outcome = open().and_then(|mut gpu| {
        let mut shown = None;
        loop {
            if let Some(why) = gpu.lost.lock().clone() {
                return Err(format!("the graphics device was lost ({why})"));
            }
            let (version, scroll) = {
                let s = shared.lock();
                (s.backdrop_version, s.scroll)
            };
            if shown
                .as_ref()
                .is_none_or(|(l, _): &(Layers, Upscale)| l.version != version)
            {
                let layers =
                    Layers::new(&gpu.device, &gpu.queue, gpu.config.format, &shared.lock());
                let up = Upscale::new(&gpu.device, gpu.config.format, (1, 1), &layers);
                shown = Some((layers, up));
            }
            let drawn = match (gpu.acquire(), &shown) {
                (Some(frame), Some((layers, still))) => {
                    let view = frame.texture().create_view(&Default::default());
                    let mut enc = gpu.device.create_command_encoder(&Default::default());
                    let window = (gpu.config.width, gpu.config.height);
                    still.draw(
                        &gpu.queue,
                        &mut enc,
                        &view,
                        layers.look(0.0, scroll, window),
                    );
                    gpu.queue.submit(Some(enc.finish()));
                    gpu.present(frame);
                    true
                }
                _ => false,
            };
            let request = if drawn {
                requests.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                requests.recv_timeout(RETRY)
            };
            match request {
                Ok(Request::Stop) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Ok(Request::Resize(w, h)) => {
                    gpu.resize(w, h);
                }
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            }
        }
    });
    // Not the visualizer's error: the next still picture or preset may well draw.
    if let Err(e) = outcome {
        tracing::warn!("visualizer: the still picture stopped: {e}");
    }
}

/// A new attach renders: no error from before stands.
pub(crate) fn starting(shared: &Mutex<Shared>, session: u64) {
    if let Some(mut s) = current(shared, session) {
        s.error = None;
    }
}

/// The renderer of `session` stopped, for `outcome`'s reason.
pub(crate) fn stopped(shared: &Mutex<Shared>, session: u64, outcome: Result<(), String>) {
    if let Err(e) = &outcome {
        tracing::warn!("visualizer stopped: {e}");
    }
    let Some(mut s) = current(shared, session) else {
        return;
    };
    s.current = None;
    if let Err(e) = outcome {
        // The preset on screen may be what brought the renderer down (a shader the driver gave up on): the next
        // attach starts with another one.
        s.sequence.leave();
        s.held = false;
        s.error = Some(e);
    }
}

/// The shared state, if `session` is still the latest attach (an older renderer no longer reports).
fn current(shared: &Mutex<Shared>, session: u64) -> Option<parking_lot::MutexGuard<'_, Shared>> {
    let s = shared.lock();
    (s.session == session).then_some(s)
}

pub(crate) struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    output: Output,
    /// The size and format of the frames (for textures, only those of the configuration count).
    config: wgpu::SurfaceConfiguration,
    /// Why the device was lost, once it is.
    lost: Arc<Mutex<Option<String>>>,
    /// Whether the surface took its configuration: only then may a frame be drawn.
    configured: bool,
    /// The graphics adapter and its backend, for Auto's memory.
    adapter: String,
}

/// Where the frames go.
enum Output {
    /// A window's (or, in the browser, a canvas's) surface.
    Surface(wgpu::Surface<'static>),
    /// Textures on a host's device (a UI toolkit's, which draws them in its window): drawn in turn, each handed to
    /// `show` once its commands are submitted. A few, so that the one shown is not the one drawn into.
    #[cfg(not(target_arch = "wasm32"))]
    Textures {
        ring: Vec<wgpu::Texture>,
        next: usize,
        show: Box<dyn FnMut(wgpu::Texture) + Send>,
    },
}

/// Textures in the ring of [`Output::Textures`].
#[cfg(not(target_arch = "wasm32"))]
const TEXTURES: usize = 3;

/// A frame to draw into.
pub(crate) enum Frame {
    Surface(wgpu::SurfaceTexture),
    #[cfg(not(target_arch = "wasm32"))]
    Texture(wgpu::Texture),
}

impl Frame {
    pub(crate) fn texture(&self) -> &wgpu::Texture {
        match self {
            Self::Surface(f) => &f.texture,
            #[cfg(not(target_arch = "wasm32"))]
            Self::Texture(t) => t,
        }
    }
}

/// The display handle of the window, for the instance (GLES needs it to present).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
struct DisplayOf<W>(Arc<W>);

#[cfg(not(target_arch = "wasm32"))]
impl<W: wgpu::rwh::HasDisplayHandle> wgpu::rwh::HasDisplayHandle for DisplayOf<W> {
    fn display_handle(&self) -> Result<wgpu::rwh::DisplayHandle<'_>, wgpu::rwh::HandleError> {
        self.0.display_handle()
    }
}

/// The error for a panic of wgpu, which it answers some driver and handle failures with.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn panicked(panic: &(dyn std::any::Any + Send)) -> String {
    let why = panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or_default();
    format!("the renderer failed: {why}")
}

/// The surface of `window` on one of `backends`.
#[cfg(not(target_arch = "wasm32"))]
fn surface<W>(
    window: &Arc<W>,
    backends: wgpu::Backends,
) -> Result<(wgpu::Instance, wgpu::Surface<'static>), String>
where
    W: wgpu::rwh::HasWindowHandle
        + wgpu::rwh::HasDisplayHandle
        + std::fmt::Debug
        + Send
        + Sync
        + 'static,
{
    let mut desc =
        wgpu::InstanceDescriptor::new_with_display_handle(Box::new(DisplayOf(Arc::clone(window))));
    desc.backends = backends;
    // No shader debug info in any build, as in release builds: with it, naga puts the WGSL source into every
    // SPIR-V module (OpSource language 10), which the Android emulator's SwiftShader crashed on.
    let mut flags = wgpu::InstanceFlags::from_build_config().with_env();
    flags.remove(wgpu::InstanceFlags::DEBUG);
    desc.flags = flags;
    let instance = wgpu::Instance::new(desc);
    let surface = instance
        .create_surface(Arc::clone(window))
        .map_err(|e| format!("cannot create the surface: {e}"))?;
    Ok((instance, surface))
}

impl Gpu {
    /// What opens `window` on the render thread. On macOS the surface is made here already: AppKit gives a window's
    /// view, and takes the layer to draw into, on the main thread alone.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn opener<W>(
        window: W,
        width: u32,
        height: u32,
    ) -> impl FnOnce() -> Result<Self, String> + Send + 'static
    where
        W: wgpu::rwh::HasWindowHandle
            + wgpu::rwh::HasDisplayHandle
            + std::fmt::Debug
            + Send
            + Sync
            + 'static,
    {
        let window = Arc::new(window);
        #[cfg(target_os = "macos")]
        let surface = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            surface(&window, wgpu::Backends::METAL)
        }))
        .unwrap_or_else(|panic| Err(panicked(panic.as_ref())));
        #[cfg(target_os = "macos")]
        return move || {
            let (instance, surface) = surface?;
            pollster::block_on(Self::open(instance, surface, width, height))
        };
        // One backend at a time: a Vulkan surface takes the window for itself on Android, and EGL
        // then cannot draw into it (`BadAlloc`, on a Fire TV whose Vulkan wgpu does not use).
        #[cfg(not(target_os = "macos"))]
        move || {
            let mut failed = String::new();
            for backends in [wgpu::Backends::VULKAN, wgpu::Backends::GL] {
                let opened = surface(&window, backends).and_then(|(instance, surface)| {
                    pollster::block_on(Self::open(instance, surface, width, height))
                });
                match opened {
                    Ok(gpu) => return Ok(gpu),
                    Err(e) => failed = e,
                }
            }
            Err(failed)
        }
    }

    /// Textures of `width` x `height` on a host's `device` and `queue`, each handed to `show` once drawn
    /// ([`Output::Textures`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn textures(
        device: wgpu::Device,
        queue: wgpu::Queue,
        width: u32,
        height: u32,
        show: Box<dyn FnMut(wgpu::Texture) + Send>,
    ) -> Result<Self, String> {
        // Not the device lost callback: the device is the host's, which has its own.
        device.on_uncaptured_error(Arc::new(|e| tracing::error!("wgpu: {e}")));
        let info = device.adapter_info();
        tracing::info!(
            "visualizer: {} ({:?}), textures {width}x{height}",
            info.name,
            info.backend
        );
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            // The engine writes its gamma-free image as is, as into a window's surface.
            format: wgpu::TextureFormat::Rgba8Unorm,
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Opaque,
            view_formats: Vec::new(),
            color_space: wgpu::SurfaceColorSpace::default(),
        };
        let mut gpu = Self {
            device,
            queue,
            output: Output::Textures {
                ring: Vec::new(),
                next: 0,
                show,
            },
            config,
            lost: Arc::new(Mutex::new(None)),
            configured: false,
            adapter: format!("{} ({:?})", info.name, info.backend),
        };
        gpu.configure();
        Ok(gpu)
    }

    /// WebGPU on `canvas`, a canvas the page handed over to the worker this runs in.
    #[cfg(target_arch = "wasm32")]
    pub(crate) async fn canvas(
        canvas: web_sys::OffscreenCanvas,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::BROWSER_WEBGPU;
        let instance = wgpu::Instance::new(desc);
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::OffscreenCanvas(canvas))
            .map_err(|e| format!("cannot create the surface: {e}"))?;
        Self::open(instance, surface, width, height).await
    }

    async fn open(
        instance: wgpu::Instance,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no graphics adapter: {e}"))?;
        let info = adapter.get_info();
        // one line per window shown: the player's cover, full screen, a second screen, the wallpaper
        tracing::info!(
            "visualizer: {} ({:?}), window {width}x{height}",
            info.name,
            info.backend
        );
        // What the adapter has: GLES devices do not reach WebGPU's default limits, and the engine checks sizes
        // against these.
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("infrasonic visualizer"),
                required_limits: adapter.limits(),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("cannot open the graphics device: {e}"))?;
        // A validation error must not abort the app; the engine checks presets with error scopes of its own.
        device.on_uncaptured_error(Arc::new(|e| tracing::error!("wgpu: {e}")));
        let lost = Arc::new(Mutex::new(None));
        let why = Arc::clone(&lost);
        device.set_device_lost_callback(move |reason, msg| {
            *why.lock() = Some(format!("{reason:?}: {msg}"));
        });
        let caps = surface.get_capabilities(&adapter);
        let mut config = surface
            .get_default_config(&adapter, width.max(1), height.max(1))
            .ok_or("the surface does not work with this adapter")?;
        // The engine writes its gamma-free image as is: an sRGB surface would brighten it.
        use wgpu::TextureFormat as F;
        if let Some(f) = [F::Rgba8Unorm, F::Bgra8Unorm]
            .into_iter()
            .find(|f| caps.formats.contains(f))
        {
            config.format = f;
        }
        config.present_mode = wgpu::PresentMode::Fifo;
        config.desired_maximum_frame_latency = 2;
        if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
            config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
        }
        let mut gpu = Self {
            device,
            queue,
            output: Output::Surface(surface),
            config,
            lost,
            configured: false,
            adapter: format!("{} ({:?})", info.name, info.backend),
        };
        gpu.configure();
        if !gpu.configured {
            return Err("the screen does not let the visualizer draw".into());
        }
        Ok(gpu)
    }

    /// Configure the surface for its size. Where that fails, wgpu would panic at the next frame:
    /// then no frame is drawn until it works again.
    fn configure(&mut self) {
        let surface = match &mut self.output {
            Output::Surface(surface) => surface,
            #[cfg(not(target_arch = "wasm32"))]
            Output::Textures { ring, .. } => {
                let size = wgpu::Extent3d {
                    width: self.config.width,
                    height: self.config.height,
                    depth_or_array_layers: 1,
                };
                *ring = (0..TEXTURES)
                    .map(|_| {
                        self.device.create_texture(&wgpu::TextureDescriptor {
                            label: Some("visualizer frame"),
                            size,
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: self.config.format,
                            usage: self.config.usage,
                            view_formats: &[],
                        })
                    })
                    .collect();
                self.configured = true;
                return;
            }
        };
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        surface.configure(&self.device, &self.config);
        #[cfg(not(target_arch = "wasm32"))]
        let error = pollster::block_on(scope.pop());
        // The browser's WebGPU reports later; its surfaces are configured as the canvas is.
        #[cfg(target_arch = "wasm32")]
        let error = {
            drop(scope);
            None::<wgpu::Error>
        };
        if let Some(e) = &error {
            tracing::warn!("visualizer: the surface cannot be configured: {e}");
        }
        self.configured = error.is_none();
    }

    fn resize(&mut self, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 || (width, height) == (self.config.width, self.config.height) {
            return false;
        }
        self.config.width = width;
        self.config.height = height;
        self.configure();
        true
    }

    fn acquire(&mut self) -> Option<Frame> {
        use wgpu::CurrentSurfaceTexture as C;
        if !self.configured {
            return None;
        }
        let surface = match &mut self.output {
            Output::Surface(surface) => surface,
            #[cfg(not(target_arch = "wasm32"))]
            Output::Textures { ring, next, .. } => {
                let t = ring.get(*next)?.clone();
                *next = (*next + 1) % ring.len();
                return Some(Frame::Texture(t));
            }
        };
        match surface.get_current_texture() {
            C::Success(t) => Some(Frame::Surface(t)),
            C::Suboptimal(t) => {
                self.configure();
                Some(Frame::Surface(t))
            }
            C::Timeout | C::Occluded => None,
            C::Outdated | C::Lost | C::Validation => {
                self.configure();
                None
            }
        }
    }

    /// Show the frame drawn, once its commands are submitted.
    fn present(&mut self, frame: Frame) {
        match (frame, &mut self.output) {
            (Frame::Surface(f), _) => self.queue.present(f),
            #[cfg(not(target_arch = "wasm32"))]
            (Frame::Texture(t), Output::Textures { show, .. }) => show(t),
            #[cfg(not(target_arch = "wasm32"))]
            (Frame::Texture(_), Output::Surface(_)) => {}
        }
    }

    fn target(&self) -> Target<'_> {
        Target {
            device: &self.device,
            queue: &self.queue,
            width: self.config.width,
            height: self.config.height,
            format: self.config.format,
        }
    }
}

/// A session and the requests of its host, rendering when a frame is due.
pub(crate) struct Runner {
    session: Session,
    requests: Receiver<Request>,
    /// When the next frame is due.
    pub(crate) next: Instant,
}

impl std::fmt::Debug for Runner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runner")
            .field("on_screen", &self.session.on_screen)
            .finish_non_exhaustive()
    }
}

impl Runner {
    pub(crate) fn new(
        gpu: Gpu,
        scope: &Arc<Scope>,
        shared: &Mutex<Shared>,
        session: u64,
        requests: Receiver<Request>,
    ) -> Result<Self, String> {
        Ok(Self {
            session: Session::new(gpu, scope, shared, session)?,
            requests,
            next: Instant::now(),
        })
    }

    /// Take up the host's requests and render a frame if one is due; `Ok(false)` once stopped.
    pub(crate) fn turn(&mut self, shared: &Mutex<Shared>) -> Result<bool, String> {
        while let Ok(r) = self.requests.try_recv() {
            if !self.session.handle(r, shared)? {
                return Ok(false);
            }
        }
        let now = Instant::now();
        let period = Duration::from_secs_f64(1.0 / f64::from(self.session.fps()));
        // Due a quarter of a frame early: the display's frames come with some jitter.
        if now + period / 4 < self.next {
            return Ok(true);
        }
        self.session.frame(shared)?;
        // Fifo presents at the display's rate; a lower `fps` waits for its own frame time.
        self.next = (self.next + period).max(now);
        Ok(true)
    }
}

struct Session {
    gpu: Gpu,
    engine: Engine,
    spec: OutputSpec,
    reader: ScopeReader,
    pcm: Vec<f32>,
    /// Audio on its way to the picture.
    pacer: Pacer,
    /// How much later than the scope gets it the audio is heard ([`Shared::latency_ms`]).
    latency: Duration,
    /// Id of the preset on screen.
    on_screen: Option<String>,
    /// The preset on screen was chosen by hand: Auto does not pass over it.
    chosen: bool,
    held: bool,
    generation: u64,
    settings: Settings,
    limits: Limits,
    collections: Collections,
    start: Instant,
    frame: u32,
    rate: FrameRate,
    shown_since: Instant,
    /// When the last frame was presented.
    presented: Instant,
    /// The blend into the preset on screen, while it runs.
    blend: Option<Blend>,
    /// The preset on screen was loaded and has not been drawn yet.
    fresh: bool,
    gpu_clock: GpuClock,
    /// Auto's governor, with [`Settings::fps`] 0, and the display rate it was made for.
    governor: Option<(Governor, f32)>,
    /// Auto's benchmark while it runs, and when its preset on screen came (none yet: it starts).
    benchmark: Option<(Benchmark, Option<Instant>)>,
    /// The engine's picture where it is smaller than the window, or where it goes over a backdrop.
    upscale: Option<Upscale>,
    /// The pictures under the preset's, how opaque the preset's picture is over them, and where the window looks
    /// in the backdrop.
    layers: Layers,
    opacity: f32,
    scroll: f32,
    /// The attach this session renders for ([`Shared::session`]).
    session: u64,
    /// A scene of the visualizer's own on screen instead of the engine's preset, and their GPU state.
    scene: Option<Scene>,
    scenes: Option<Scenes>,
    #[cfg(not(target_arch = "wasm32"))]
    ahead: Ahead,
}

/// The preparation of the preset that comes next, on a thread of its own while the one on screen plays
/// ([`lactea::Preparer`]): its shaders are translated and their pipelines built, and those of the blend into it,
/// before it is loaded; on a slow device or under Metal that is most of a switch. For a scene, the scenes' GPU state.
/// Not in the browser, whose worker has one thread: there it would only move the stall.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Ahead {
    /// The preset on screen the last preparation was for.
    after: Option<String>,
    worker: Option<std::thread::JoinHandle<()>>,
    scenes: Option<std::thread::JoinHandle<Scenes>>,
}

impl Session {
    fn new(
        gpu: Gpu,
        scope: &Arc<Scope>,
        shared: &Mutex<Shared>,
        session: u64,
    ) -> Result<Self, String> {
        let (collections, settings, limits, generation) = {
            let s = shared.lock();
            (
                s.collections.clone(),
                s.settings.clone(),
                s.limits,
                s.generation,
            )
        };
        let spec = scope.format().unwrap_or(OutputSpec {
            sample_rate: DEFAULT_RATE,
            channels: 2,
        });
        let capacity =
            (f64::from(spec.sample_rate) * SCOPE_SECONDS) as usize * spec.channels.max(1);
        let reader = scope.open(capacity);
        let engine = new_engine(gpu.target(), spec, &settings, &limits, &collections)?;
        let layers = Layers::none(&gpu.device, &gpu.queue, gpu.config.format);
        let now = Instant::now();
        let mut session = Self {
            gpu,
            engine,
            spec,
            reader,
            pcm: Vec::new(),
            pacer: Pacer::new(spec),
            latency: Duration::ZERO,
            on_screen: None,
            chosen: false,
            held: false,
            generation,
            settings,
            limits,
            collections,
            start: now,
            frame: 0,
            rate: FrameRate::new(now),
            shown_since: now,
            presented: now,
            blend: None,
            fresh: false,
            gpu_clock: GpuClock::new(now),
            governor: None,
            benchmark: None,
            upscale: None,
            layers,
            opacity: 1.0,
            scroll: 0.5,
            session,
            scene: None,
            scenes: None,
            #[cfg(not(target_arch = "wasm32"))]
            ahead: Ahead::default(),
        };
        session.resume(shared);
        session.follow_auto(shared)?;
        Ok(session)
    }

    /// Do what the host asks; `Ok(false)` to stop.
    fn handle(&mut self, r: Request, shared: &Mutex<Shared>) -> Result<bool, String> {
        match r {
            Request::Stop => return Ok(false),
            Request::Resize(w, h) => {
                if self.gpu.resize(w, h) {
                    self.fit()?;
                    if let Some(scenes) = &mut self.scenes {
                        scenes.resize(&self.gpu.target());
                    }
                }
            }
            Request::Next | Request::Previous | Request::Show(_) if self.benchmark.is_some() => {
                // A preset chosen ends the benchmark with what it measured so far.
                self.end_benchmark(shared)?;
                return self.handle(r, shared);
            }
            Request::Next => self.switch(Switch::Next, false, shared),
            Request::Previous => self.switch(Switch::Previous, false, shared),
            Request::Show(id) => self.switch(Switch::Show(id), false, shared),
            Request::Redraw => {}
            Request::Flush => {
                self.pcm.clear();
                self.reader.read(&mut self.pcm);
                self.pcm.clear();
                self.pacer.clear();
            }
        }
        Ok(true)
    }

    fn frame(&mut self, shared: &Mutex<Shared>) -> Result<(), String> {
        if let Some(why) = self.gpu.lost.lock().clone() {
            return Err(format!("the graphics device was lost ({why})"));
        }
        self.follow_shared(shared)?;
        self.follow_backdrop(shared)?;
        self.benchmark_on(shared)?;
        let preset_seconds = f64::from(self.settings.preset_seconds);
        if preset_seconds > 0.0
            && self.benchmark.is_none()
            && !self.held
            && self.shown_since.elapsed().as_secs_f64() >= preset_seconds
        {
            self.switch(Switch::Next, false, shared);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.prepare_upcoming(shared);
        self.feed_audio(shared)?;
        let Some(frame) = self.gpu.acquire() else {
            return Ok(());
        };
        let view = frame.texture().create_view(&Default::default());
        let drawing = Instant::now();
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        let clock = FrameClock {
            time: self.start.elapsed().as_secs_f64(),
            frame: self.frame,
        };
        // what presets see as `fps`
        self.engine.set_fps(self.fps().round() as u32);
        let picture = self.upscale.as_ref().map_or(&view, |up| &up.view);
        match self.scene {
            Some(scene) => {
                let target = self.gpu.target();
                scenes(&mut self.scenes, &target).render(
                    scene,
                    &target,
                    &mut enc,
                    picture,
                    &self.settings,
                );
            }
            None => self.engine.render(&mut enc, picture, clock),
        }
        if let Some(up) = &self.upscale {
            let window = (self.gpu.config.width, self.gpu.config.height);
            let look = self.layers.look(self.opacity, self.scroll, window);
            up.draw(&self.gpu.queue, &mut enc, &view, look);
        }
        let encoded = drawing.elapsed().as_secs_f32();
        // The first frame after a load may compile shaders: it says nothing about the GPU's time for a frame. The
        // benchmark measures every frame.
        let measure = !self.fresh
            && self
                .gpu_clock
                .due(&self.gpu.device, drawing, self.benchmark.is_some());
        let submitted = self.gpu.queue.submit(Some(enc.finish()));
        if measure {
            self.gpu_clock
                .measure(&self.gpu.device, &self.gpu.queue, submitted);
        }
        let drawn = drawing.elapsed();
        self.gpu.present(frame);
        self.frame = self.frame.wrapping_add(1);
        let now = Instant::now();
        let wait = now.saturating_duration_since(self.presented);
        let blending = self
            .blend
            .as_ref()
            .is_some_and(|b| b.counts(self.presented, now));
        self.blend = self.blend.take().filter(|b| now < b.until);
        self.presented = now;
        let gpu = self.gpu_clock.took();
        let span = self.rate.frame(now);
        let fresh = std::mem::take(&mut self.fresh);
        if let Some((benchmark, _)) = &mut self.benchmark {
            if let Some(took) = gpu {
                benchmark.frame(encoded, took.as_secs_f32());
            }
            return Ok(());
        }
        let quiet = fresh || self.blend.is_some() || self.shown_since.elapsed() < SETTLING;
        let window = (self.gpu.config.width, self.gpu.config.height);
        let (fps, (width, height)) = (self.fps(), self.picture());
        let (Some(id), Some(mut s)) = (&self.on_screen, current(shared, self.session)) else {
            return Ok(());
        };
        if fresh {
            s.performance.first_frame(id, drawn);
        }
        if blending {
            s.performance.blend_frame(id, wait);
        }
        if let Some(took) = gpu {
            // the CPU's time is measured as often as the GPU's
            s.performance.gpu(id, took);
            s.performance.cpu(id, encoded);
        }
        let mut moved = None;
        if let Some((governor, _)) = &mut self.governor {
            if !fresh && !measure {
                governor.cpu(encoded);
            }
            if let Some(took) = gpu {
                governor.gpu(took.as_secs_f32());
            }
            if let Some(span) = &span {
                moved = governor.span(span, quiet, window, &mut s.auto);
            }
            if moved == Some(Move::TooSlow) {
                tracing::info!(
                    "visualizer: {id} is too slow for this device, passed over from now on"
                );
                let slow = s.auto.slow().cloned().collect();
                s.sequence.pass_over(slow);
            }
        }
        if let Some(span) = span {
            s.fps = span.fps();
            s.performance
                .add(id, span, fps.round() as u32, width.max(height));
            s.rendering = Some(Rendering {
                fps,
                width,
                height,
                auto: self.governor.is_some(),
            });
        }
        drop(s);
        match moved {
            Some(Move::To(_)) => self.fit()?,
            Some(Move::TooSlow) if !self.held && !self.chosen => {
                self.switch(Switch::Next, false, shared)
            }
            _ => {}
        }
        Ok(())
    }

    /// Once the blend into the preset on screen is over, prepare the one after it ([`Ahead`]).
    #[cfg(not(target_arch = "wasm32"))]
    fn prepare_upcoming(&mut self, shared: &Mutex<Shared>) {
        let ahead = &mut self.ahead;
        if self.blend.is_some()
            || self.benchmark.is_some()
            || ahead.after == self.on_screen
            || ahead.worker.as_ref().is_some_and(|w| !w.is_finished())
        {
            return;
        }
        ahead.after = self.on_screen.clone();
        let Some(id) = current(shared, self.session).and_then(|mut s| s.sequence.upcoming()) else {
            return;
        };
        if Scene::from_name(&id).is_none() {
            let blends = self.settings.transition_seconds > 0.0;
            ahead.worker = prepare(&self.engine, &self.collections, &id, blends);
        } else if self.scenes.is_none() && ahead.scenes.is_none() {
            ahead.scenes = prepare_scenes(&self.gpu);
        }
    }

    /// The scenes' GPU state prepared ahead, once a scene is shown; waits for what is left of its preparation.
    #[cfg(not(target_arch = "wasm32"))]
    fn take_prepared_scenes(&mut self) {
        let Some(Ok(mut scenes)) = self.ahead.scenes.take().map(|w| w.join()) else {
            return;
        };
        if self.scenes.is_none() {
            // the window may have changed meanwhile
            scenes.resize(&self.gpu.target());
            self.scenes = Some(scenes);
        }
    }

    /// Frames per second asked for: as set, or Auto's for the preset on screen (the slower one's of the two while
    /// they blend), or as many as the display shows while the benchmark runs.
    fn fps(&self) -> f32 {
        if self.benchmark.is_some() {
            return 120.0;
        }
        match &self.governor {
            Some((g, _)) => {
                let fps = g.level().fps;
                self.blend.as_ref().map_or(fps, |b| fps.min(b.fps))
            }
            None => self.settings.fps.clamp(1, 120) as f32,
        }
    }

    /// The size of the preset's picture: Auto's for the preset on screen, else the window's, at most
    /// [`Settings::max_side`] on its longest side.
    fn picture(&self) -> (u32, u32) {
        let (w, h) = (self.gpu.config.width, self.gpu.config.height);
        if self.benchmark.is_some() || self.scene.is_some() {
            return (w, h);
        }
        let (w, h) = match &self.governor {
            Some((g, _)) => g.level().size(w, h),
            None => (w, h),
        };
        crate::auto::Level::fit(w, h, self.settings.max_side)
    }

    /// Bring the engine to the picture's size and frame rate: smaller than the window, it renders into the
    /// [`Upscale`]. A new size clears the presets' pictures.
    fn fit(&mut self) -> Result<(), String> {
        let (w, h) = self.picture();
        let window = (self.gpu.config.width, self.gpu.config.height);
        if self.engine.window_size() != (w, h) {
            self.engine
                .resize(w, h)
                .map_err(|e| format!("cannot resize: {e}"))?;
        }
        let fitting = self
            .upscale
            .as_ref()
            .is_some_and(|u| u.size == (w, h) && u.format == self.gpu.config.format);
        if (w, h) == window && !self.layers.on {
            self.upscale = None;
        } else if !fitting {
            self.upscale = Some(Upscale::new(
                &self.gpu.device,
                self.gpu.config.format,
                (w, h),
                &self.layers,
            ));
        }
        Ok(())
    }

    /// Take up the host's backdrop and cover, the picture's opacity over them and the scroll.
    fn follow_backdrop(&mut self, shared: &Mutex<Shared>) -> Result<(), String> {
        {
            let s = shared.lock();
            self.opacity = s.opacity;
            self.scroll = s.scroll;
            if s.backdrop_version == self.layers.version {
                return Ok(());
            }
            self.layers = Layers::new(
                &self.gpu.device,
                &self.gpu.queue,
                self.gpu.config.format,
                &s,
            );
        }
        // its picture binds the new layers
        self.upscale = None;
        self.fit()
    }

    /// Follow [`Settings::fps`] and the display's rate into Auto and out of it; on a device Auto knows nothing of,
    /// start the benchmark.
    fn follow_auto(&mut self, shared: &Mutex<Shared>) -> Result<(), String> {
        // Phones that switch between 60 and 120 Hz report rates a little off.
        let hz = self.settings.display_hz.round();
        if self.settings.fps != 0 {
            self.governor = None;
            self.benchmark = None;
            if let Some(mut s) = current(shared, self.session) {
                s.benchmarking = false;
                s.sequence.pass_over(HashSet::new());
            }
            return self.fit();
        }
        let Some(mut s) = current(shared, self.session) else {
            return Ok(());
        };
        s.auto.for_device(&self.gpu.adapter);
        let slow = s.auto.slow().cloned().collect();
        s.sequence.pass_over(slow);
        if self.governor.as_ref().is_none_or(|(_, made)| *made != hz) {
            let mut governor = Governor::new(hz);
            if let Some(id) = &self.on_screen {
                governor.enter(id, &s.auto);
            }
            self.governor = Some((governor, hz));
        }
        if self.benchmark.is_none() && s.auto.is_new() {
            self.benchmark = Benchmark::new(|id| self.collections.contains(id)).map(|b| (b, None));
            s.benchmarking = self.benchmark.is_some();
        }
        drop(s);
        self.fit()
    }

    /// Run the benchmark on: its next preset once the one on screen had its time, and at its end the start level and
    /// the order's preset.
    fn benchmark_on(&mut self, shared: &Mutex<Shared>) -> Result<(), String> {
        let Some((benchmark, since)) = &mut self.benchmark else {
            return Ok(());
        };
        match since {
            Some(t) if t.elapsed().as_secs_f32() < BENCHMARK_SECONDS => return Ok(()),
            Some(_) => benchmark.at += 1,
            None => {}
        }
        *since = Some(Instant::now());
        if let Some(id) = benchmark.presets.get(benchmark.at).cloned() {
            self.fit()?;
            match load_item(
                &mut self.engine,
                &mut self.scene,
                &self.collections,
                &id,
                Transition::Cut,
            ) {
                Ok(()) => {
                    self.fresh = true;
                    self.on_screen = Some(id);
                }
                Err(e) => tracing::warn!("benchmark: cannot show preset {id}: {e}"),
            }
            return Ok(());
        }
        self.end_benchmark(shared)
    }

    /// End the benchmark: presets not seen yet start at the level it found (at 30 fps at the window's size if it
    /// measured nothing, ended early), and the order's preset comes back.
    fn end_benchmark(&mut self, shared: &Mutex<Shared>) -> Result<(), String> {
        let Some((benchmark, _)) = self.benchmark.take() else {
            return Ok(());
        };
        let window = (self.gpu.config.width, self.gpu.config.height);
        let start = self
            .governor
            .as_ref()
            .and_then(|(g, _)| g.start_from(&benchmark, window));
        if let Some(mut s) = current(shared, self.session) {
            s.auto.start = Some(start.map_or(1, |l| u8::try_from(l).unwrap_or(u8::MAX)));
            s.benchmarking = false;
        }
        tracing::info!("visualizer: Auto starts presets at level {start:?}");
        self.resume(shared);
        self.fit()
    }

    /// Take up changes the host made: collections and limits rebuild the engine, settings apply at once, and a
    /// preset the order no longer plays makes way for the next.
    fn follow_shared(&mut self, shared: &Mutex<Shared>) -> Result<(), String> {
        let (collections, settings, limits, generation, standing) = {
            let s = shared.lock();
            self.held = s.held;
            self.latency = Duration::from_millis(u64::from(s.latency_ms));
            if s.generation == self.generation {
                return Ok(());
            }
            (
                s.collections.clone(),
                s.settings.clone(),
                s.limits,
                s.generation,
                s.sequence.current().is_some(),
            )
        };
        self.generation = generation;
        let rebuild = collections != self.collections || limits != self.limits;
        self.settings = settings;
        self.follow_auto(shared)?;
        if rebuild {
            self.collections = collections;
            self.limits = limits;
            self.engine = new_engine(
                self.gpu.target(),
                self.spec,
                &self.settings,
                &self.limits,
                &self.collections,
            )?;
            self.resume(shared);
        } else if !standing {
            self.switch(Switch::Next, false, shared);
        }
        Ok(())
    }

    /// Hand the audio that is heard by now, less the delay, to the engine; a new stream format rebuilds it (the
    /// analysis depends on the sample rate).
    fn feed_audio(&mut self, shared: &Mutex<Shared>) -> Result<(), String> {
        self.pcm.clear();
        self.reader.read(&mut self.pcm);
        if let Some(spec) = self.reader.format()
            && spec != self.spec
            && spec.channels > 0
        {
            self.spec = spec;
            self.pcm.clear();
            self.pacer = Pacer::new(spec);
            self.engine = new_engine(
                self.gpu.target(),
                spec,
                &self.settings,
                &self.limits,
                &self.collections,
            )?;
            self.resume(shared);
            return Ok(());
        }
        let now = Instant::now();
        self.pacer.push(&self.pcm, now, self.latency);
        self.pcm.clear();
        let delay = Duration::from_millis(u64::from(self.settings.delay_ms.min(MAX_DELAY_MS)));
        self.pacer.take(now, delay, &mut self.pcm);
        let channels = self.spec.channels.max(1);
        let keep = (f64::from(self.spec.sample_rate) * MAX_PCM_SECONDS) as usize * channels;
        let frames_start = self.pcm.len().saturating_sub(keep) / channels * channels;
        if self.pcm.len() > frames_start {
            self.engine
                .push_pcm_f32(&self.pcm[frames_start..], channels);
        }
        if let Some(scene) = self.scene {
            let target = self.gpu.target();
            scenes(&mut self.scenes, &target).push(
                scene,
                &target,
                &self.pcm[frames_start..],
                self.spec,
                &self.settings,
            );
        }
        Ok(())
    }

    /// Show the preset the order stands at again (on a new engine), or the next one.
    fn resume(&mut self, shared: &Mutex<Shared>) {
        self.on_screen = None;
        // a new engine: what was prepared was for the old one
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.ahead.after = None;
        }
        // The browser has no thread to build the blend's pipelines in while a preset plays; before the first picture
        // they stall nothing that shows.
        #[cfg(target_arch = "wasm32")]
        if self.settings.transition_seconds > 0.0 {
            self.engine.preparer().prepare_transitions();
        }
        let standing = shared.lock().sequence.current().map(str::to_owned);
        self.switch(standing.map_or(Switch::Next, Switch::Show), true, shared);
    }

    /// Move the order and show the preset it moves to; one that fails to load is passed over.
    fn switch(&mut self, mut to: Switch, cut: bool, shared: &Mutex<Shared>) {
        let transition = if cut || self.settings.transition_seconds <= 0.0 {
            Transition::Cut
        } else {
            Transition::Soft {
                seconds: f64::from(self.settings.transition_seconds),
            }
        };
        for _ in 0..LOAD_RETRIES {
            let next = {
                let Some(mut guard) = current(shared, self.session) else {
                    return;
                };
                let s = &mut *guard;
                match &to {
                    Switch::Next => s.sequence.next(),
                    Switch::Previous => s.sequence.previous(),
                    Switch::Show(id) => s.sequence.show(id, &s.collections),
                }
            };
            let Some(id) = next else { return };
            self.shown_since = Instant::now();
            if self.on_screen.as_ref() == Some(&id) {
                return;
            }
            let started = Instant::now();
            let blends = matches!(transition, Transition::Soft { .. })
                && self.scene.is_none()
                && self.on_screen.is_some();
            let leaving = self.fps();
            if let Some((governor, _)) = &mut self.governor
                && let Some(s) = current(shared, self.session)
            {
                governor.enter(&id, &s.auto);
            }
            if Scene::from_name(&id).is_none()
                && let Err(e) = self.fit()
            {
                tracing::warn!("visualizer: {e}");
            }
            match load_item(
                &mut self.engine,
                &mut self.scene,
                &self.collections,
                &id,
                transition,
            ) {
                Ok(()) => {
                    let now = Instant::now();
                    if let Some(mut s) = current(shared, self.session) {
                        s.current = Some(id.clone());
                        s.performance.loaded(&id, now - started);
                    }
                    self.fresh = self.scene.is_none();
                    #[cfg(not(target_arch = "wasm32"))]
                    if !self.fresh {
                        self.take_prepared_scenes();
                    }
                    self.blend = (blends && self.fresh).then(|| Blend {
                        from: now,
                        until: now
                            + Duration::from_secs_f64(f64::from(self.settings.transition_seconds)),
                        fps: leaving,
                    });
                    if let Err(e) = self.fit() {
                        tracing::warn!("visualizer: {e}");
                    }
                    self.on_screen = Some(id);
                    self.chosen = matches!(to, Switch::Show(_)) && !cut;
                    return;
                }
                Err(e) => {
                    tracing::warn!("cannot show preset {id}: {e}");
                    if let Some(mut s) = current(shared, self.session) {
                        s.sequence.failed(&id);
                    }
                    if matches!(to, Switch::Show(_)) {
                        to = Switch::Next;
                    }
                }
            }
        }
    }
}

/// Counts the frames presented, for the rate the host shows and the performance of the preset on screen: once a
/// second, the frames since the last time and the longest wait between two of them. A wait longer than [`PAUSE`] (the
/// browser asks for no frames while the page is hidden) is no frame of the preset: the count starts anew.
#[derive(Debug)]
struct FrameRate {
    since: Instant,
    last: Instant,
    frames: u32,
    longest: Duration,
}

/// The longest wait between two frames that is still counted.
const PAUSE: Duration = Duration::from_secs(2);

impl FrameRate {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            last: now,
            frames: 0,
            longest: Duration::ZERO,
        }
    }

    /// A frame was presented `now`; a second after the last count, the new one.
    fn frame(&mut self, now: Instant) -> Option<Span> {
        let wait = now.saturating_duration_since(self.last);
        if wait > PAUSE {
            *self = Self::new(now);
            return None;
        }
        self.last = now;
        self.frames += 1;
        self.longest = self.longest.max(wait);
        let elapsed = now.duration_since(self.since);
        if elapsed < Duration::from_secs(1) {
            return None;
        }
        let span = Span {
            seconds: elapsed.as_secs_f32(),
            frames: self.frames,
            longest: self.longest,
        };
        *self = Self::new(now);
        Some(span)
    }
}

enum Switch {
    Next,
    Previous,
    Show(String),
}

/// A blend into the next preset, from when it was loaded until it ends, at the frame rate of the preset before.
#[derive(Debug)]
struct Blend {
    from: Instant,
    until: Instant,
    fps: f32,
}

impl Blend {
    /// Whether the wait between frames presented at `last` and `now` belongs to the blend: the load, which the frame
    /// before it waits for, is measured on its own.
    fn counts(&self, last: Instant, now: Instant) -> bool {
        last >= self.from && now <= self.until && now - last <= PAUSE
    }
}

/// The preset's picture at a smaller size than the window (Auto's [`crate::auto::Level::side`]), or over a backdrop:
/// the engine renders into it, and it is drawn over the window, scaled up smoothly, over the backdrop as opaque as
/// asked.
struct Upscale {
    view: wgpu::TextureView,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    /// The layers under the picture and how it lies over them ([`Layers::look`]).
    under: wgpu::BindGroup,
    look: wgpu::Buffer,
}

const UPSCALE: &str = r"
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var scaling: sampler;
struct Out { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> Out {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return Out(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}
@group(1) @binding(0) var backdrop: texture_2d<f32>;
@group(1) @binding(1) var cover: texture_2d<f32>;
// over: opacity, keyed (1) or not (0), the backdrop's left edge and width in the window; place: the cover's
struct Look { over: vec4<f32>, place: vec4<f32> };
@group(1) @binding(2) var<uniform> look: Look;
@fragment fn fs(o: Out) -> @location(0) vec4<f32> {
    let p = textureSample(picture, scaling, o.uv);
    var b = textureSample(backdrop, scaling, vec2<f32>(look.over.z + o.uv.x * look.over.w, o.uv.y)).rgb;
    let size = max(look.place.zw - look.place.xy, vec2<f32>(1e-6));
    let at = (o.uv - look.place.xy) / size;
    let c = textureSample(cover, scaling, clamp(at, vec2<f32>(0.0), vec2<f32>(1.0)));
    let inside = select(0.0, 1.0, all(at >= vec2<f32>(0.0)) && all(at <= vec2<f32>(1.0)));
    b = b * (1.0 - c.a * inside) + c.rgb * inside;
    // keyed: the preset's dark parts let the layers through, its bright ones lie over them
    let key = mix(1.0, smoothstep(0.02, 0.3, max(p.r, max(p.g, p.b))), look.over.y);
    return vec4<f32>(mix(b, p.rgb, look.over.x * key), 1.0);
}
";

impl Upscale {
    fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        (width, height): (u32, u32),
        layers: &Layers,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("upscale"),
            source: wgpu::ShaderSource::Wgsl(UPSCALE.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("upscale"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("upscale"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("upscale"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let look = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("look"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let under = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("backdrop"),
            layout: &pipeline.get_bind_group_layout(1),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&layers.backdrop),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&layers.cover),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: look.as_entire_binding(),
                },
            ],
        });
        Self {
            view,
            size: (width, height),
            format,
            pipeline,
            group,
            under,
            look,
        }
    }

    /// Draw the picture over `out`, over the layers as [`Layers::look`] says.
    fn draw(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        out: &wgpu::TextureView,
        look: [f32; 8],
    ) {
        let bytes: Vec<u8> = look.iter().flat_map(|f| f.to_le_bytes()).collect();
        queue.write_buffer(&self.look, 0, &bytes);
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("upscale"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: out,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_bind_group(1, &self.under, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// The pictures under the preset's: the backdrop (one black pixel without one) and the cover over it (one clear
/// pixel without one), as textures for a window of `format`.
pub(crate) struct Layers {
    /// [`Shared::backdrop_version`] they were made at.
    version: u64,
    backdrop: wgpu::TextureView,
    cover: wgpu::TextureView,
    /// There is a backdrop; its width over its height.
    on: bool,
    aspect: f32,
    /// Where the cover lies: left, top, right, bottom, as fractions of the window.
    place: [f32; 4],
}

impl Layers {
    /// No layers: the picture alone.
    fn none(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        Self {
            // a version no backdrop has: the first frame takes up the one there is
            version: u64::MAX,
            backdrop: texture(device, queue, format, None, [0, 0, 0, 255]),
            cover: texture(device, queue, format, None, [0; 4]),
            on: false,
            aspect: 1.0,
            place: [0.0; 4],
        }
    }

    /// The layers `s` holds.
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        s: &Shared,
    ) -> Self {
        let backdrop = s.backdrop.as_deref();
        let cover = s.cover.as_ref().filter(|_| backdrop.is_some());
        Self {
            version: s.backdrop_version,
            backdrop: texture(device, queue, format, backdrop, [0, 0, 0, 255]),
            cover: texture(device, queue, format, cover.map(|(c, _)| &**c), [0; 4]),
            on: backdrop.is_some(),
            aspect: backdrop.map_or(1.0, |b| b.width as f32 / b.height as f32),
            place: cover.map_or([0.0; 4], |(_, place)| *place),
        }
    }

    /// How the picture lies over the layers in a `window` of this size: `opacity` opaque and keyed over a backdrop
    /// (opaque without one), and the part of a wider backdrop that `scroll` asks for, for the shader.
    fn look(&self, opacity: f32, scroll: f32, (width, height): (u32, u32)) -> [f32; 8] {
        if !self.on {
            return [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        }
        let shown = (width as f32 / height.max(1) as f32 / self.aspect).min(1.0);
        let [left, top, right, bottom] = self.place;
        [
            opacity,
            1.0,
            scroll * (1.0 - shown),
            shown,
            left,
            top,
            right,
            bottom,
        ]
    }
}

/// `image` as a texture for a window of `format` (one pixel of `none` without one): its bytes as they are, as the
/// engine writes its picture.
fn texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
    image: Option<&Image>,
    none: [u8; 4],
) -> wgpu::TextureView {
    let (width, height, rgba) =
        image.map_or((1, 1, &none[..]), |b| (b.width, b.height, &b.rgba[..]));
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("layer"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if format.is_srgb() {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: None,
        },
        size,
    );
    texture.create_view(&Default::default())
}

/// Measures how long the GPU takes for a frame, every [`GPU_SAMPLE_EVERY`]: from the submit until the queue reports
/// the work done. Natively the render thread waits for the GPU to be idle before that submit and for the frame after
/// it, so the time is that frame's alone and the report comes at once. In the browser, where nothing can wait, the
/// report comes a few frames later and may include frames queued before.
#[derive(Debug)]
struct GpuClock {
    next: Instant,
    /// When the measured submit went out, and once the GPU has done it, how long it took.
    submitted: Instant,
    took: Arc<Mutex<Option<Duration>>>,
}

impl GpuClock {
    fn new(now: Instant) -> Self {
        Self {
            next: now + GPU_SAMPLE_EVERY,
            submitted: now,
            took: Arc::default(),
        }
    }

    /// Whether the next submit is measured (`always`, or every while); then (natively) once the GPU is idle.
    fn due(&mut self, device: &wgpu::Device, now: Instant, always: bool) -> bool {
        if now < self.next && !always {
            return false;
        }
        self.next = now + GPU_SAMPLE_EVERY;
        #[cfg(not(target_arch = "wasm32"))]
        let _ = device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(GPU_WAIT),
        });
        #[cfg(target_arch = "wasm32")]
        let _ = device;
        self.submitted = Instant::now();
        true
    }

    /// Measure `submission`, which just went out.
    fn measure(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        submission: wgpu::SubmissionIndex,
    ) {
        let (took, since) = (Arc::clone(&self.took), self.submitted);
        queue.on_submitted_work_done(move || *took.lock() = Some(since.elapsed()));
        #[cfg(not(target_arch = "wasm32"))]
        let _ = device.poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(GPU_WAIT),
        });
        #[cfg(target_arch = "wasm32")]
        let _ = (device, submission);
    }

    /// The time of the last frame measured, once.
    fn took(&self) -> Option<Duration> {
        self.took.lock().take()
    }
}

/// Audio on its way to the picture. Every sample is stamped with when it is heard: what the scope gives is heard
/// up to the moment it is read, plus the host's latency. It is given out once that moment, plus the delay, has come.
/// So the picture moves evenly even where the audio arrives in large blocks (the web player's worker sends 43 ms at
/// a time) and follows the sound where it is heard later than played.
#[derive(Debug)]
struct Pacer {
    pending: VecDeque<f32>,
    /// When the first pending frame is heard, or (nothing pending) the frame after the last one given out.
    first: Option<Instant>,
    rate: u64,
    channels: usize,
}

/// Audio held back at most: the longest delay and latency, with room.
const MAX_PENDING_SECONDS: u64 = 3;
/// Stamps may be this far from when the audio is heard before they are corrected: more than the jitter of the
/// blocks, less than one notices.
const SLACK: Duration = Duration::from_millis(40);

impl Pacer {
    fn new(spec: OutputSpec) -> Self {
        Self {
            pending: VecDeque::new(),
            first: None,
            rate: u64::from(spec.sample_rate.max(1)),
            channels: spec.channels.max(1),
        }
    }

    fn time(&self, frames: usize) -> Duration {
        Duration::from_nanos(frames as u64 * 1_000_000_000 / self.rate)
    }

    fn clear(&mut self) {
        self.pending.clear();
        self.first = None;
    }

    /// Take `pcm`, read from the scope at `now`, heard `latency` later.
    fn push(&mut self, pcm: &[f32], now: Instant, latency: Duration) {
        let frames = pcm.len() / self.channels;
        if frames == 0 {
            return;
        }
        let start = (now + latency)
            .checked_sub(self.time(frames))
            .unwrap_or(now);
        let first = match self.first {
            None => start,
            // never before what was given out
            Some(f) if self.pending.is_empty() => f.max(start),
            // after what is pending, unless that drifted away from the clock
            Some(f) => {
                let end = f + self.time(self.pending.len() / self.channels);
                if end > start + SLACK {
                    f.checked_sub(end - start).unwrap_or(f)
                } else if start > end + SLACK {
                    f + (start - end)
                } else {
                    f
                }
            }
        };
        self.first = Some(first);
        self.pending.extend(&pcm[..frames * self.channels]);
        let max = (self.rate * MAX_PENDING_SECONDS) as usize * self.channels;
        if self.pending.len() > max {
            let drop = (self.pending.len() - max) / self.channels;
            self.pending.drain(..drop * self.channels);
            self.first = Some(first + self.time(drop));
        }
    }

    /// Move to `out` the audio heard by `now` less `delay`.
    fn take(&mut self, now: Instant, delay: Duration, out: &mut Vec<f32>) {
        let (Some(first), Some(due)) = (self.first, now.checked_sub(delay)) else {
            return;
        };
        if due <= first {
            return;
        }
        let frames = ((due - first).as_secs_f64() * self.rate as f64).round() as usize;
        let frames = frames.min(self.pending.len() / self.channels);
        out.extend(self.pending.drain(..frames * self.channels));
        self.first = Some(first + self.time(frames));
    }
}

/// The GPU state of the scenes, made the first time one is shown.
fn scenes<'a>(scenes: &'a mut Option<Scenes>, target: &Target<'_>) -> &'a mut Scenes {
    scenes.get_or_insert_with(|| Scenes::new(target))
}

/// Show preset `id`: a scene of the visualizer's own, or a preset of the collections loaded into the engine.
fn load_item(
    engine: &mut Engine,
    scene: &mut Option<Scene>,
    collections: &Collections,
    id: &str,
    transition: Transition,
) -> Result<(), String> {
    if let Some(s) = Scene::from_name(id) {
        *scene = Some(s);
        return Ok(());
    }
    // After a scene, a blend would start from a preset that is no longer on screen.
    let transition = if scene.is_some() {
        Transition::Cut
    } else {
        transition
    };
    load(engine, collections, id, transition)?;
    *scene = None;
    Ok(())
}

/// Prepare the load of preset `id`, and with `blends` the blend into it, on a thread of its own; nothing for a preset
/// that cannot be read (its load reports that).
#[cfg(not(target_arch = "wasm32"))]
fn prepare(
    engine: &Engine,
    collections: &Collections,
    id: &str,
    blends: bool,
) -> Option<std::thread::JoinHandle<()>> {
    let bytes = collections.read(id).ok()?;
    let preparer = engine.preparer();
    std::thread::Builder::new()
        .name("visualizer-prepare".into())
        .spawn(move || {
            if blends {
                preparer.prepare_transitions();
            }
            preparer.prepare(&bytes);
        })
        .ok()
}

/// Make the scenes' GPU state on a thread of its own.
#[cfg(not(target_arch = "wasm32"))]
fn prepare_scenes(gpu: &Gpu) -> Option<std::thread::JoinHandle<Scenes>> {
    let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
    let (width, height, format) = (gpu.config.width, gpu.config.height, gpu.config.format);
    std::thread::Builder::new()
        .name("visualizer-prepare".into())
        .spawn(move || {
            Scenes::new(&Target {
                device: &device,
                queue: &queue,
                width,
                height,
                format,
            })
        })
        .ok()
}

pub(crate) fn load(
    engine: &mut Engine,
    collections: &Collections,
    id: &str,
    transition: Transition,
) -> Result<(), String> {
    let bytes = collections.read(id)?;
    engine
        .load_preset(&bytes, preset_name(id), transition)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The target an engine renders into: device, queue, size and format.
pub(crate) struct Target<'a> {
    pub(crate) device: &'a wgpu::Device,
    pub(crate) queue: &'a wgpu::Queue,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) format: wgpu::TextureFormat,
}

pub(crate) fn new_engine(
    target: Target<'_>,
    spec: OutputSpec,
    settings: &Settings,
    limits: &Limits,
    collections: &Collections,
) -> Result<Engine, String> {
    let cfg = EngineConfig {
        width: target.width,
        height: target.height,
        output_format: target.format,
        sample_rate: spec.sample_rate,
        // Auto sets it with the preset's level
        fps: if settings.fps == 0 {
            30
        } else {
            settings.fps.clamp(1, 120)
        },
        auto_compat: true,
        // the host decides when to change presets
        preset_duration: 1e9,
        loop_budget: Some(limits.loop_budget),
        memory_budget: Some(limits.memory_budget),
        shader_loop_budget: Some(limits.shader_loop_budget),
        ..EngineConfig::default()
    };
    let mut engine = Engine::new(target.device, target.queue, cfg)
        .map_err(|e| format!("cannot start the engine: {e}"))?;
    // Lactea's default traces every line pixel by pixel on the CPU, exact to projectM for its comparisons; the GPU's
    // own lines look the same and take a fraction of the CPU's time, which TV boxes lack. Inherited by the renderers
    // of later presets.
    engine
        .renderer_mut()
        .set_stroke_raster(lactea_render::StrokeRaster::Native);
    engine.set_texture_provider(collections.textures(limits.texture_bytes));
    Ok(engine)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{device, picture, pixels};

    const PRESET: &str = "[preset00]\nMILKDROP_PRESET_VERSION=201\nPSVERSION=2\nPSVERSION_WARP=2\nPSVERSION_COMP=2\n\
        zoom=1.01\nwave_r=1\nwave_g=0.5\nwave_b=0.2\nwave_a=1\nper_frame_1=wave_r = 0.5 + 0.5*sin(time);\n\
        comp_1=`shader_body { ret = tex2D(sampler_main, uv).xyz + float3(0.2, 0.1, 0.3); }\n";

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn the_frame_rate_counts_the_frames_of_each_second() {
        let start = Instant::now();
        let mut rate = FrameRate::new(start);
        let at = |n: u32| start + Duration::from_secs_f64(f64::from(n) / 60.0);
        assert_eq!((1..60).filter_map(|n| rate.frame(at(n))).count(), 0);
        let span = rate.frame(at(60)).expect("a rate after a second");
        assert!((span.fps() - 60.0).abs() < 0.1, "{span:?}");
        // the next second at half the rate, with a stutter
        assert_eq!(
            (1..30)
                .filter(|n| *n != 10)
                .filter_map(|n| rate.frame(at(60 + 2 * n)))
                .count(),
            0
        );
        let span = rate.frame(at(120)).expect("a rate after the next second");
        assert!((span.fps() - 29.0).abs() < 0.1, "{span:?}");
        assert_eq!(span.longest, at(82) - at(78));
        // a pause (the page hidden) is not counted
        let later = at(120) + PAUSE * 2;
        assert!(rate.frame(later).is_none());
        let span = (1..=60)
            .find_map(|n| rate.frame(later + ms(n * 1000 / 60)))
            .expect("a rate a second after the pause");
        assert!((span.fps() - 60.0).abs() < 1.0, "{span:?}");
    }

    #[test]
    fn only_the_frames_after_the_load_count_for_the_blend() {
        let t = Instant::now();
        let blend = Blend {
            from: t + ms(500),
            until: t + ms(3000),
            fps: 30.0,
        };
        // the frame that waited for the load
        assert!(!blend.counts(t, t + ms(520)));
        assert!(blend.counts(t + ms(520), t + ms(600)));
        assert!(blend.counts(t + ms(2990), t + ms(3000)));
        assert!(!blend.counts(t + ms(2990), t + ms(3010)));
        // the page was hidden
        assert!(!blend.counts(t + ms(520), t + ms(520) + PAUSE * 2));
    }

    #[test]
    fn the_gpu_clock_measures_a_frame_every_while() {
        let Some((device, queue)) = device() else {
            eprintln!("SKIP: no wgpu adapter");
            return;
        };
        let start = Instant::now();
        let mut clock = GpuClock::new(start);
        assert!(!clock.due(&device, start, false));
        assert!(clock.due(&device, start + GPU_SAMPLE_EVERY, false));
        let texture = picture(&device, 256, 256);
        let view = texture.create_view(&Default::default());
        let mut enc = device.create_command_encoder(&Default::default());
        enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::RED),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        let submitted = queue.submit(Some(enc.finish()));
        clock.measure(&device, &queue, submitted);
        let took = clock.took().expect("measured at once");
        assert!(took < GPU_WAIT, "{took:?}");
        assert_eq!(clock.took(), None, "reported once");
        assert!(!clock.due(&device, start + GPU_SAMPLE_EVERY + ms(100), false));
        assert!(clock.due(&device, start + GPU_SAMPLE_EVERY + ms(100), true));
    }

    #[test]
    fn a_smaller_picture_fills_the_window() {
        let Some((device, queue)) = device() else {
            eprintln!("SKIP: no wgpu adapter");
            return;
        };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let layers = Layers::none(&device, &queue, format);
        let up = Upscale::new(&device, format, (4, 2), &layers);
        let window = picture(&device, 16, 8);
        let mut enc = device.create_command_encoder(&Default::default());
        enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &up.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 1.0,
                        g: 0.0,
                        b: 0.5,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        up.draw(
            &queue,
            &mut enc,
            &window.create_view(&Default::default()),
            layers.look(1.0, 0.5, (16, 8)),
        );
        queue.submit(Some(enc.finish()));
        let px = pixels(&device, &queue, &window);
        assert_eq!(px.len(), 16 * 8);
        assert!(
            px.iter()
                .all(|p| p[0] == 255 && p[1] == 0 && p[2].abs_diff(128) <= 1),
            "{:?}",
            &px[..4]
        );
    }

    /// Layers of `backdrop` and `cover` placed at `place`, as the host sets them.
    fn layers_of(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        backdrop: Image,
        cover: Option<(Image, [f32; 4])>,
    ) -> Layers {
        let shared = Shared {
            backdrop: Some(Arc::new(backdrop)),
            cover: cover.map(|(c, place)| (Arc::new(c), place)),
            ..Default::default()
        };
        Layers::new(device, queue, wgpu::TextureFormat::Rgba8Unorm, &shared)
    }

    /// Render `picture_colour` through `layers` into an 8 x 4 window, as `look` says.
    fn through(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layers: &Layers,
        picture_colour: wgpu::Color,
        look: [f32; 8],
    ) -> Vec<[u8; 4]> {
        let up = Upscale::new(device, wgpu::TextureFormat::Rgba8Unorm, (8, 4), layers);
        let window = picture(device, 8, 4);
        let mut enc = device.create_command_encoder(&Default::default());
        enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &up.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(picture_colour),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        up.draw(
            queue,
            &mut enc,
            &window.create_view(&Default::default()),
            look,
        );
        queue.submit(Some(enc.finish()));
        pixels(device, queue, &window)
    }

    #[test]
    fn the_picture_lies_over_the_backdrop_as_opaque_as_asked() {
        let Some((device, queue)) = device() else {
            eprintln!("SKIP: no wgpu adapter");
            return;
        };
        // a backdrop blue on the left, green on the right, stretched over the window
        let backdrop = Image {
            width: 2,
            height: 1,
            rgba: vec![0, 0, 255, 255, 0, 255, 0, 255],
        };
        let layers = layers_of(&device, &queue, backdrop, None);
        let red = wgpu::Color::RED;
        let px = through(&device, &queue, &layers, red, layers.look(0.0, 0.5, (8, 4)));
        assert_eq!(px[0], [0, 0, 255, 255], "the backdrop alone");
        assert_eq!(px[7], [0, 255, 0, 255]);
        let px = through(
            &device,
            &queue,
            &layers,
            red,
            layers.look(0.25, 0.5, (8, 4)),
        );
        assert!(
            px[0][0].abs_diff(64) <= 1 && px[0][2].abs_diff(191) <= 1,
            "{:?}",
            px[0]
        );
        let px = through(&device, &queue, &layers, red, layers.look(1.0, 0.5, (8, 4)));
        assert!(
            px.iter().all(|p| *p == [255, 0, 0, 255]),
            "the picture alone: {:?}",
            px[0]
        );
        // the preset's black lets the backdrop through, however opaque
        let px = through(
            &device,
            &queue,
            &layers,
            wgpu::Color::BLACK,
            layers.look(1.0, 0.5, (8, 4)),
        );
        assert_eq!(px[0], [0, 0, 255, 255], "keyed out");
        // without a backdrop nothing is keyed
        let none = Layers::none(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let px = through(
            &device,
            &queue,
            &none,
            wgpu::Color::BLACK,
            none.look(0.3, 0.5, (8, 4)),
        );
        assert_eq!(px[0], [0, 0, 0, 255]);
    }

    #[test]
    fn a_wide_backdrop_scrolls_under_the_cover() {
        let Some((device, queue)) = device() else {
            eprintln!("SKIP: no wgpu adapter");
            return;
        };
        // twice as wide as the window: blue on its left half, green on its right half
        let backdrop = Image {
            width: 8,
            height: 1,
            rgba: [[0, 0, 255, 255]; 4]
                .into_iter()
                .chain([[0, 255, 0, 255]; 4])
                .flatten()
                .collect(),
        };
        // a white cover, half clear, on the right half of the window
        let cover = Image {
            width: 1,
            height: 1,
            rgba: vec![128, 128, 128, 128],
        };
        let layers = layers_of(
            &device,
            &queue,
            backdrop,
            Some((cover, [0.5, 0.0, 1.0, 1.0])),
        );
        let black = wgpu::Color::BLACK;
        let left = through(
            &device,
            &queue,
            &layers,
            black,
            layers.look(0.0, 0.0, (8, 4)),
        );
        assert_eq!(left[1], [0, 0, 255, 255], "the backdrop's left half");
        assert!(
            left[6][0].abs_diff(128) <= 1 && left[6][2].abs_diff(255) <= 1,
            "the cover over it: {:?}",
            left[6]
        );
        let right = through(
            &device,
            &queue,
            &layers,
            black,
            layers.look(0.0, 1.0, (8, 4)),
        );
        assert_eq!(right[1], [0, 255, 0, 255], "the backdrop's right half");
        assert!(
            right[6][0].abs_diff(128) <= 1 && right[6][1].abs_diff(255) <= 1,
            "the cover stays: {:?}",
            right[6]
        );
    }

    #[test]
    fn audio_is_given_out_when_it_is_heard_less_the_delay() {
        // mono at 1 kHz: a frame a millisecond
        let mut p = Pacer::new(OutputSpec {
            sample_rate: 1000,
            channels: 1,
        });
        let t = Instant::now();
        let block = |from: usize| (from..from + 100).map(|i| i as f32).collect::<Vec<_>>();
        let mut out = Vec::new();
        // Read as it is heard, no delay: all of it at once, as before there was a pacer.
        p.push(&block(0), t, Duration::ZERO);
        p.take(t, Duration::ZERO, &mut out);
        assert_eq!(out, block(0));
        // A delay of 50 ms gives out half of the next block now, the rest 50 ms later.
        out.clear();
        p.push(&block(100), t + ms(100), Duration::ZERO);
        p.take(t + ms(100), ms(50), &mut out);
        assert_eq!(out, block(100)[..50]);
        out.clear();
        p.take(t + ms(150), ms(50), &mut out);
        assert_eq!(out, block(100)[50..]);
        // A block heard 300 ms after it arrives comes out evenly over those 300 ms.
        let mut p = Pacer::new(OutputSpec {
            sample_rate: 1000,
            channels: 1,
        });
        let big: Vec<f32> = (0..300).map(|i| i as f32).collect();
        p.push(&big, t, ms(300));
        for (at, until) in [(0, 0), (100, 100), (250, 250), (400, 300)] {
            out.clear();
            p.take(t + ms(at), Duration::ZERO, &mut out);
            let given = out.last().map_or(0, |s| *s as usize + 1);
            assert_eq!(given, until, "at {at} ms");
        }
    }

    #[test]
    fn stamps_that_drift_from_the_clock_are_corrected() {
        let spec = OutputSpec {
            sample_rate: 1000,
            channels: 2,
        };
        let t = Instant::now();
        let mut out = Vec::new();
        // 300 ms pending, heard from t on. The next block is heard 420 ms later than they end: all of it moves.
        let mut p = Pacer::new(spec);
        p.push(&[0.0; 600], t, ms(300));
        p.push(&[1.0; 200], t + ms(10), ms(810));
        p.take(t + ms(400), Duration::ZERO, &mut out);
        assert!(out.is_empty());
        p.take(t + ms(720), Duration::ZERO, &mut out);
        assert_eq!(out, [0.0; 600]);
        out.clear();
        p.take(t + ms(820), Duration::ZERO, &mut out);
        assert_eq!(out, [1.0; 200]);
        // Heard earlier than they end: what is pending moves forward.
        let mut p = Pacer::new(spec);
        p.push(&[0.0; 600], t, ms(300));
        p.push(&[1.0; 200], t, ms(200));
        out.clear();
        p.take(t, Duration::ZERO, &mut out);
        assert_eq!(out, [0.0; 400]);
        // Within the slack nothing moves.
        let mut p = Pacer::new(spec);
        p.push(&[0.0; 600], t, ms(300));
        p.push(&[1.0; 200], t, ms(420));
        out.clear();
        p.take(t + ms(300), Duration::ZERO, &mut out);
        assert_eq!(out, [0.0; 600]);
        // After a flush nothing old comes out.
        p.clear();
        out.clear();
        p.take(t + ms(2000), Duration::ZERO, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn renders_a_collection_preset_within_the_phone_limits() {
        let Some((device, queue)) = device() else {
            eprintln!("SKIP: no wgpu adapter");
            return;
        };
        let dir = tempfile::tempdir().expect("tmp");
        std::fs::create_dir_all(dir.path().join("presets/Test")).expect("mkdir");
        std::fs::write(dir.path().join("presets/Test/glow.milk"), PRESET).expect("write");
        let collections = Collections::new(&[dir.path().into()], Vec::new());
        assert!(collections.contains("Test/glow.milk"));
        let (w, h) = (64, 36);
        let texture = picture(&device, w, h);
        let view = texture.create_view(&Default::default());
        let target = Target {
            device: &device,
            queue: &queue,
            width: w,
            height: h,
            format: wgpu::TextureFormat::Rgba8Unorm,
        };
        let spec = OutputSpec {
            sample_rate: 48_000,
            channels: 2,
        };
        let mut engine = new_engine(
            target,
            spec,
            &Settings::default(),
            &Limits::phone(),
            &collections,
        )
        .expect("engine");
        // prepared on a thread of its own, as the preset that comes next, with the blend into it; unknown presets
        // are not
        prepare(&engine, &collections, "Test/glow.milk", true)
            .expect("a worker")
            .join()
            .expect("prepared");
        assert!(prepare(&engine, &collections, "Test/gone.milk", true).is_none());
        load(&mut engine, &collections, "Test/glow.milk", Transition::Cut).expect("load");
        // the GPU draws the lines, also for a preset loaded after the engine started
        assert_eq!(
            engine.renderer().stroke_raster(),
            lactea_render::StrokeRaster::Native
        );
        let pcm: Vec<f32> = (0..1600 * 2)
            .map(|i| ((i as f32) * 0.03).sin() * 0.5)
            .collect();
        for frame in 0..10 {
            engine.push_pcm_f32(&pcm, 2);
            let mut enc = device.create_command_encoder(&Default::default());
            engine.render(
                &mut enc,
                &view,
                FrameClock {
                    time: f64::from(frame) / 30.0,
                    frame,
                },
            );
            queue.submit(Some(enc.finish()));
        }
        // read the last frame back: the composite shader adds a colour, so it is not black
        assert!(
            pixels(&device, &queue, &texture)
                .iter()
                .any(|px| px[0] > 30 && px[2] > 50),
            "the frame is black"
        );
        let usage = engine.expression_usage().expect("usage");
        assert!(!usage.loops_cut && !usage.memory_refused);
    }
}

// SPDX-License-Identifier: GPL-3.0-only
//! The preset bench: presets rendered off screen with a fixed piece of music and a fixed clock, every frame timed. The
//! runner is `examples/preset_bench.rs` (`scripts/preset-bench.sh`).
//!
//! Per frame it measures the CPU (audio, the preset's expressions, recording the commands), the wall clock from the
//! submit until the GPU is done (what the app's error report shows as "gpu ms", driver and clocking included), and,
//! where the adapter has timestamp queries, the GPU's own time between the frame's first and last command.

use std::time::{Duration, Instant};

use infrasonic_engine::output::OutputSpec;
use lactea::{Engine, FrameClock, Transition};

use crate::builtin::{Scene, Scenes};
use crate::render::{Target, load, new_engine};
use crate::{Collections, Limits, Settings};

const RATE: u32 = 48_000;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// The longest the bench waits for one frame of the GPU.
const GPU_WAIT: Duration = Duration::from_secs(10);

/// What the bench renders.
#[derive(Debug, Clone)]
pub struct Options {
    pub width: u32,
    pub height: u32,
    /// Seconds the blend from the preset before takes, as in the app; 0 cuts.
    pub transition_seconds: f64,
    /// Frames rendered after the load and before measuring: the blend, shaders compiled late, caches filled.
    pub warmup: u32,
    pub frames: u32,
    /// The rate the presets are told and the clock follows; the bench itself renders as fast as it can.
    pub fps: u32,
    /// Prepare each preset before its load, as the app does outside the browser while the preset before plays.
    pub ahead: bool,
}

/// Milliseconds per frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Stats {
    pub mean: f64,
    pub p95: f64,
    pub max: f64,
}

impl Stats {
    fn of(mut ms: Vec<f64>) -> Self {
        if ms.is_empty() {
            return Self::default();
        }
        ms.sort_by(f64::total_cmp);
        let p95 = ms[((ms.len() - 1) as f64 * 0.95).round() as usize];
        Self {
            mean: ms.iter().sum::<f64>() / ms.len() as f64,
            p95,
            max: ms[ms.len() - 1],
        }
    }
}

/// The times of one preset.
#[derive(Debug, Clone)]
pub struct Timing {
    /// The preparation before the load, with [`Options::ahead`].
    pub prepare: Option<Duration>,
    pub load: Duration,
    /// The first frame after the load, CPU and GPU, where shaders are compiled.
    pub first: Duration,
    /// The longest frame of the warmup, CPU and GPU: the stall a switch of presets shows (the blend's frames).
    pub warmup_max: Duration,
    pub cpu: Stats,
    /// Submit until the GPU is done, by the wall clock.
    pub wall: Stats,
    /// The GPU's own time from timestamp queries; `None` where the adapter has none.
    pub gpu: Option<Stats>,
}

/// A device without a window, an engine and the picture they render into.
pub struct Bench {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter: String,
    view: wgpu::TextureView,
    timestamps: Option<Timestamps>,
    engine: Engine,
    scenes: Option<Scenes>,
    collections: Collections,
    settings: Settings,
    options: Options,
    music: Vec<f32>,
}

impl Bench {
    /// Open the default adapter of `backends` and an engine with the app's limits.
    pub fn new(
        backends: wgpu::Backends,
        collections: Collections,
        options: Options,
    ) -> Result<Self, String> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = backends;
        let instance = wgpu::Instance::new(desc);
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .map_err(|e| format!("no graphics adapter: {e}"))?;
        let info = adapter.get_info();
        let features = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("preset bench"),
            required_features: features,
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .map_err(|e| format!("cannot open the graphics device: {e}"))?;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: wgpu::Extent3d {
                width: options.width,
                height: options.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let settings = Settings {
            fps: options.fps,
            ..Settings::default()
        };
        let target = Target {
            device: &device,
            queue: &queue,
            width: options.width,
            height: options.height,
            format: FORMAT,
        };
        let spec = OutputSpec {
            sample_rate: RATE,
            channels: 2,
        };
        let engine = new_engine(target, spec, &settings, &Limits::phone(), &collections)?;
        // as the app does before the first blend
        if options.transition_seconds > 0.0 {
            engine.preparer().prepare_transitions();
        }
        Ok(Self {
            timestamps: (!features.is_empty()).then(|| Timestamps::new(&device)),
            adapter: format!("{} ({:?}, {})", info.name, info.backend, info.driver),
            view: texture.create_view(&Default::default()),
            device,
            queue,
            engine,
            scenes: None,
            collections,
            settings,
            options,
            music: music(),
        })
    }

    /// The adapter's name, backend and driver.
    pub fn adapter(&self) -> &str {
        &self.adapter
    }

    /// Whether the GPU's own time is measured.
    pub fn has_timestamps(&self) -> bool {
        self.timestamps.is_some()
    }

    /// Load preset `id` (or a scene of the visualizer's own) and time its frames.
    pub fn run(&mut self, id: &str) -> Result<Timing, String> {
        let scene = Scene::from_name(id);
        let preparing = Instant::now();
        if self.options.ahead {
            match scene {
                Some(_) if self.scenes.is_none() => {
                    self.scenes = Some(Scenes::new(&Target {
                        device: &self.device,
                        queue: &self.queue,
                        width: self.options.width,
                        height: self.options.height,
                        format: FORMAT,
                    }));
                }
                Some(_) => {}
                None => self.engine.preparer().prepare(&self.collections.read(id)?),
            }
        }
        let prepare = self.options.ahead.then(|| preparing.elapsed());
        let started = Instant::now();
        if scene.is_none() {
            let transition = match self.options.transition_seconds {
                s if s > 0.0 => Transition::Soft { seconds: s },
                _ => Transition::Cut,
            };
            load(&mut self.engine, &self.collections, id, transition)?;
        }
        let load = started.elapsed();
        let (o, mut frame) = (self.options.clone(), 0);
        let per_frame = (RATE / o.fps.max(1)) as usize * 2;
        let (mut cpu, mut wall, mut gpu) = (Vec::new(), Vec::new(), Vec::new());
        let (mut first, mut warmup_max) = (Duration::ZERO, Duration::ZERO);
        for n in 0..o.warmup + o.frames {
            let at = (n as usize * per_frame) % (self.music.len() - per_frame);
            let pcm = &self.music[at..at + per_frame];
            let drawing = Instant::now();
            let mut enc = self.device.create_command_encoder(&Default::default());
            if let Some(t) = &self.timestamps {
                t.mark(&mut enc, 0);
            }
            let target = Target {
                device: &self.device,
                queue: &self.queue,
                width: o.width,
                height: o.height,
                format: FORMAT,
            };
            match scene {
                Some(scene) => {
                    let scenes = self.scenes.get_or_insert_with(|| Scenes::new(&target));
                    let spec = OutputSpec {
                        sample_rate: RATE,
                        channels: 2,
                    };
                    scenes.push(scene, &target, pcm, spec, &self.settings);
                    scenes.render(scene, &target, &mut enc, &self.view, &self.settings);
                }
                None => {
                    self.engine.push_pcm_f32(pcm, 2);
                    self.engine.set_fps(o.fps);
                    let time = f64::from(frame) / f64::from(o.fps.max(1));
                    self.engine
                        .render(&mut enc, &self.view, FrameClock { time, frame });
                    frame += 1;
                }
            }
            if let Some(t) = &self.timestamps {
                t.mark(&mut enc, 1);
                t.resolve(&mut enc);
            }
            let encoded = drawing.elapsed();
            let submitted = Instant::now();
            let index = self.queue.submit(Some(enc.finish()));
            self.device
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(index),
                    timeout: Some(GPU_WAIT),
                })
                .map_err(|e| format!("the GPU did not finish a frame: {e}"))?;
            let done = submitted.elapsed();
            let took = self
                .timestamps
                .as_ref()
                .and_then(|t| t.read(&self.device, &self.queue));
            if n == 0 {
                first = encoded + done;
            }
            if n < o.warmup {
                warmup_max = warmup_max.max(encoded + done);
            } else {
                cpu.push(encoded.as_secs_f64() * 1e3);
                wall.push(done.as_secs_f64() * 1e3);
                gpu.extend(took);
            }
        }
        Ok(Timing {
            prepare,
            load,
            first,
            warmup_max,
            cpu: Stats::of(cpu),
            wall: Stats::of(wall),
            gpu: (!gpu.is_empty()).then(|| Stats::of(gpu)),
        })
    }
}

impl std::fmt::Debug for Bench {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bench")
            .field("adapter", &self.adapter)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

/// Two timestamps around a frame's commands, written by empty compute passes (which needs only
/// [`wgpu::Features::TIMESTAMP_QUERY`], not timestamps inside encoders).
#[derive(Debug)]
struct Timestamps {
    set: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    read: wgpu::Buffer,
}

impl Timestamps {
    fn new(device: &wgpu::Device) -> Self {
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("timestamps"),
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        Self {
            set: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolved: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            read: buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ),
        }
    }

    fn mark(&self, enc: &mut wgpu::CommandEncoder, index: u32) {
        enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("timestamp"),
            timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
                query_set: &self.set,
                beginning_of_pass_write_index: Some(index),
                end_of_pass_write_index: None,
            }),
        });
    }

    fn resolve(&self, enc: &mut wgpu::CommandEncoder) {
        enc.resolve_query_set(&self.set, 0..2, &self.resolved, 0);
        enc.copy_buffer_to_buffer(&self.resolved, 0, &self.read, 0, 16);
    }

    /// The milliseconds between the two marks of the frame just done.
    fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<f64> {
        let slice = self.read.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let ticks = {
            let data = slice.get_mapped_range().ok()?;
            let at = |i: usize| u64::from_le_bytes(data[i..i + 8].try_into().unwrap_or_default());
            at(8).saturating_sub(at(0))
        };
        self.read.unmap();
        Some(ticks as f64 * f64::from(queue.get_timestamp_period()) / 1e6)
    }
}

/// Four seconds of stereo music at 120 bpm: a bass drum on every beat, a hi-hat between, a chord and a little noise,
/// so that presets which follow bass, mid and treble all move.
fn music() -> Vec<f32> {
    use std::f32::consts::TAU;
    let mut noise = 0x2545_f491_u32;
    (0..RATE * 4)
        .flat_map(|i| {
            let t = i as f32 / RATE as f32;
            let beat = (t * 2.0).fract();
            let kick =
                (-beat * 25.0).exp() * (TAU * (50.0 + 80.0 * (-beat * 40.0).exp()) * t).sin();
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let white = noise as f32 / u32::MAX as f32 - 0.5;
            let hat = (-((beat + 0.5).fract()) * 60.0).exp() * white;
            let chord: f32 = [220.0, 277.2, 329.6]
                .iter()
                .map(|f| (TAU * f * t).sin())
                .sum();
            let l = 0.5 * kick + 0.3 * hat + 0.08 * chord + 0.02 * white;
            let r = 0.5 * kick + 0.2 * hat + 0.08 * chord - 0.02 * white;
            [l, r]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_take_mean_p95_and_max() {
        let s = Stats::of((1..=100).map(f64::from).collect());
        assert_eq!((s.mean, s.p95, s.max), (50.5, 95.0, 100.0));
        assert_eq!(Stats::of(Vec::new()).max, 0.0);
    }

    #[test]
    fn times_a_preset_and_a_scene() {
        let dir = tempfile::tempdir().expect("tmp");
        std::fs::create_dir_all(dir.path().join("presets")).expect("mkdir");
        std::fs::write(
            dir.path().join("presets/wave.milk"),
            "[preset00]\nwave_r=1\nwave_a=1\nzoom=1.01\nper_frame_1=wave_g = 0.5 + 0.5*sin(time);\n",
        )
        .expect("write");
        let options = Options {
            width: 64,
            height: 36,
            transition_seconds: 0.05,
            warmup: 4,
            frames: 5,
            fps: 60,
            ahead: false,
        };
        let collections = Collections::new(&[dir.path().into()], Vec::new());
        let Ok(mut bench) = Bench::new(wgpu::Backends::all(), collections, options) else {
            eprintln!("SKIP: no wgpu adapter");
            return;
        };
        for ahead in [false, true] {
            bench.options.ahead = ahead;
            for id in ["wave.milk", crate::WATERFALL] {
                let t = bench.run(id).expect("timed");
                assert!(t.cpu.mean > 0.0 && t.cpu.max >= t.cpu.p95, "{id}: {t:?}");
                assert!(t.wall.mean > 0.0 && t.warmup_max >= t.first, "{id}: {t:?}");
                assert_eq!(t.gpu.is_some(), bench.has_timestamps());
                assert_eq!(t.prepare.is_some(), ahead, "{id}: {t:?}");
            }
        }
        assert!(bench.run("gone.milk").is_err());
    }
}

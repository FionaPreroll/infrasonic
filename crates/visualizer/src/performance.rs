// SPDX-License-Identifier: GPL-3.0-only
//! How each preset runs on this device: its frame rate while it is on screen, the CPU's and the GPU's time for a frame, how long it
//! takes to load and how its first frames and the blend into it go, for finding the presets that are too heavy ([`Visualizer::performance`](crate::Visualizer::performance), [`table`] for
//! the error report). A showing that falls well below the frame rate asked for is also logged, so that the log keeps
//! the slow presets of earlier runs.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::time::Duration;

/// Presets measured at most; for a new one beyond, the one measured shortest goes.
const MAX_PRESETS: usize = 2000;
/// A showing below this share of the frame rate asked for is logged as slow.
const SLOW: f32 = 0.8;
/// Shorter showings are not logged (a preset skipped at once says little).
const MIN_LOGGED_SECONDS: f32 = 5.0;

/// How a preset ran since the visualizer started.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PresetPerformance {
    pub id: String,
    /// Seconds measured on screen.
    pub seconds: f32,
    /// Frames presented in them.
    pub frames: u32,
    /// The frame rate asked for, and the longest side of the picture, the last time it was on screen.
    pub target_fps: u32,
    pub side: u32,
    /// Frames per second in its slowest second.
    pub slowest_fps: f32,
    /// The longest time between two of its frames, in milliseconds (a stutter).
    pub longest_frame_ms: u32,
    /// The longest time it took to load, in milliseconds.
    pub load_ms: u32,
    /// The longest time its first frame after a load took to hand to the GPU, in milliseconds: some drivers compile
    /// the shaders only then.
    pub first_frame_ms: u32,
    /// The longest time between two frames while it blended in, in milliseconds (the load itself not counted).
    pub blend_frame_ms: u32,
    /// The GPU's time for one of its frames, in milliseconds, on average over [`Self::gpu_frames`] frames measured.
    pub gpu_ms: f32,
    pub gpu_frames: u32,
    /// The CPU's time for one of its frames (its equations, and handing the frame to the GPU), in milliseconds, on
    /// average over [`Self::cpu_frames`] frames measured: where it is long, a smaller picture does not help.
    pub cpu_ms: f32,
    pub cpu_frames: u32,
}

impl PresetPerformance {
    /// Frames per second over all its time on screen; 0 before a second was measured.
    pub fn fps(&self) -> f32 {
        if self.seconds > 0.0 {
            self.frames as f32 / self.seconds
        } else {
            0.0
        }
    }

    /// The share of the frame rate asked for that it reached.
    fn share(&self) -> f32 {
        self.fps() / self.target_fps.max(1) as f32
    }
}

/// About a second of frames, counted by the render loop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Span {
    pub(crate) seconds: f32,
    pub(crate) frames: u32,
    /// The longest time between two frames.
    pub(crate) longest: Duration,
}

impl Span {
    pub(crate) fn fps(&self) -> f32 {
        self.frames as f32 / self.seconds
    }
}

/// The measurements of all presets, and of the showing on screen.
#[derive(Debug, Default)]
pub(crate) struct Performance {
    presets: HashMap<String, PresetPerformance>,
    showing: Option<Showing>,
}

#[derive(Debug)]
struct Showing {
    id: String,
    seconds: f32,
    frames: u32,
    target_fps: u32,
}

impl Performance {
    /// Preset `id` was on screen for `span`, at `target_fps` asked for and a picture of `side` pixels at most.
    pub(crate) fn add(&mut self, id: &str, span: Span, target_fps: u32, side: u32) {
        if self.showing.as_ref().is_some_and(|s| s.id != id) {
            self.end_showing();
        }
        let s = self.showing.get_or_insert_with(|| Showing {
            id: id.to_owned(),
            seconds: 0.0,
            frames: 0,
            target_fps,
        });
        s.seconds += span.seconds;
        s.frames += span.frames;
        s.target_fps = target_fps;
        let p = self.entry(id);
        p.slowest_fps = if p.seconds > 0.0 {
            p.slowest_fps.min(span.fps())
        } else {
            span.fps()
        };
        p.seconds += span.seconds;
        p.frames += span.frames;
        p.target_fps = target_fps;
        p.side = side;
        p.longest_frame_ms = p.longest_frame_ms.max(millis(span.longest));
    }

    /// Preset `id` took `took` to load.
    pub(crate) fn loaded(&mut self, id: &str, took: Duration) {
        let p = self.entry(id);
        p.load_ms = p.load_ms.max(millis(took));
    }

    /// The first frame of preset `id` after its load took `took` to hand to the GPU.
    pub(crate) fn first_frame(&mut self, id: &str, took: Duration) {
        let p = self.entry(id);
        p.first_frame_ms = p.first_frame_ms.max(millis(took));
    }

    /// While preset `id` blended in, two frames were `wait` apart.
    pub(crate) fn blend_frame(&mut self, id: &str, wait: Duration) {
        let p = self.entry(id);
        p.blend_frame_ms = p.blend_frame_ms.max(millis(wait));
    }

    /// The GPU took `took` for a frame of preset `id`.
    pub(crate) fn gpu(&mut self, id: &str, took: Duration) {
        let p = self.entry(id);
        average(&mut p.gpu_ms, &mut p.gpu_frames, took);
    }

    /// The CPU took `secs` seconds for a frame of preset `id`.
    pub(crate) fn cpu(&mut self, id: &str, secs: f32) {
        let p = self.entry(id);
        average(
            &mut p.cpu_ms,
            &mut p.cpu_frames,
            Duration::from_secs_f32(secs),
        );
    }

    /// Nothing is on screen any more.
    pub(crate) fn end_showing(&mut self) {
        let Some(s) = self.showing.take() else {
            return;
        };
        let fps = s.frames as f32 / s.seconds.max(f32::EPSILON);
        if s.seconds >= MIN_LOGGED_SECONDS && fps < SLOW * s.target_fps as f32 {
            tracing::info!(
                "visualizer: slow preset {}: {fps:.1} of {} fps for {:.0} s",
                s.id,
                s.target_fps,
                s.seconds
            );
        }
    }

    pub(crate) fn all(&self) -> Vec<PresetPerformance> {
        self.presets.values().cloned().collect()
    }

    fn entry(&mut self, id: &str) -> &mut PresetPerformance {
        if !self.presets.contains_key(id) && self.presets.len() >= MAX_PRESETS {
            let least = self
                .presets
                .values()
                .min_by(|a, b| a.seconds.total_cmp(&b.seconds))
                .map(|p| p.id.clone());
            if let Some(least) = least {
                self.presets.remove(&least);
            }
        }
        self.presets
            .entry(id.to_owned())
            .or_insert_with(|| PresetPerformance {
                id: id.to_owned(),
                seconds: 0.0,
                frames: 0,
                target_fps: 0,
                side: 0,
                slowest_fps: 0.0,
                longest_frame_ms: 0,
                load_ms: 0,
                first_frame_ms: 0,
                blend_frame_ms: 0,
                gpu_ms: 0.0,
                gpu_frames: 0,
                cpu_ms: 0.0,
                cpu_frames: 0,
            })
    }
}

/// Add `took` to the average `ms` of `frames`.
fn average(ms: &mut f32, frames: &mut u32, took: Duration) {
    *frames = frames.saturating_add(1);
    *ms += (took.as_secs_f32() * 1000.0 - *ms) / *frames as f32;
}

fn millis(d: Duration) -> u32 {
    u32::try_from(d.as_millis()).unwrap_or(u32::MAX)
}

/// `presets` as a table, the ones furthest below the frame rate asked for first.
pub fn table(presets: &[PresetPerformance]) -> String {
    let mut rows: Vec<&PresetPerformance> = presets.iter().collect();
    rows.sort_by(|a, b| {
        let measured = |p: &PresetPerformance| p.seconds > 0.0;
        measured(b)
            .cmp(&measured(a))
            .then(a.share().total_cmp(&b.share()))
            .then(b.load_ms.cmp(&a.load_ms))
    });
    let mut out = String::from(
        "  fps  asked  side  slowest  longest frame  cpu ms  gpu ms  load ms  first frame  blend frame  seconds  preset\n",
    );
    let ms = |ms: f32, frames: u32| {
        if frames > 0 {
            format!("{ms:.1}")
        } else {
            "-".into()
        }
    };
    for p in rows {
        let _ = writeln!(
            out,
            "{:>5.1}  {:>5}  {:>4}  {:>7.1}  {:>10} ms  {:>6}  {:>6}  {:>7}  {:>8} ms  {:>8} ms  {:>7.0}  {}",
            p.fps(),
            p.target_fps,
            p.side,
            p.slowest_fps,
            p.longest_frame_ms,
            ms(p.cpu_ms, p.cpu_frames),
            ms(p.gpu_ms, p.gpu_frames),
            p.load_ms,
            p.first_frame_ms,
            p.blend_frame_ms,
            p.seconds,
            p.id
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(frames: u32, longest_ms: u64) -> Span {
        Span {
            seconds: 1.0,
            frames,
            longest: Duration::from_millis(longest_ms),
        }
    }

    #[test]
    fn seconds_add_up_per_preset() {
        let mut p = Performance::default();
        p.loaded("A/heavy.milk", Duration::from_millis(900));
        p.add("A/heavy.milk", span(20, 120), 60, 1920);
        p.add("A/heavy.milk", span(10, 400), 60, 1920);
        p.add("A/light.milk", span(60, 17), 60, 1920);
        p.loaded("A/heavy.milk", Duration::from_millis(300));
        p.first_frame("A/heavy.milk", Duration::from_millis(250));
        p.blend_frame("A/heavy.milk", Duration::from_millis(90));
        p.blend_frame("A/heavy.milk", Duration::from_millis(60));
        p.gpu("A/heavy.milk", Duration::from_millis(40));
        p.gpu("A/heavy.milk", Duration::from_millis(50));
        p.cpu("A/heavy.milk", 0.004);
        p.cpu("A/heavy.milk", 0.006);
        let all = p.all();
        let heavy = all.iter().find(|x| x.id == "A/heavy.milk").expect("heavy");
        assert_eq!(
            (heavy.seconds, heavy.frames, heavy.target_fps),
            (2.0, 30, 60)
        );
        assert_eq!(heavy.fps(), 15.0);
        assert_eq!(heavy.slowest_fps, 10.0);
        assert_eq!((heavy.longest_frame_ms, heavy.load_ms), (400, 900));
        assert_eq!((heavy.first_frame_ms, heavy.blend_frame_ms), (250, 90));
        assert_eq!((heavy.gpu_ms, heavy.gpu_frames), (45.0, 2));
        assert!((heavy.cpu_ms - 5.0).abs() < 1e-3 && heavy.cpu_frames == 2);

        let table = table(&all);
        let lines: Vec<&str> = table.lines().collect();
        assert!(lines[0].contains("fps") && lines[0].ends_with("preset"));
        assert!(lines[1].ends_with("A/heavy.milk"), "{table}");
        assert_eq!(
            lines[1].split_whitespace().collect::<Vec<_>>(),
            [
                "15.0",
                "60",
                "1920",
                "10.0",
                "400",
                "ms",
                "5.0",
                "45.0",
                "900",
                "250",
                "ms",
                "90",
                "ms",
                "2",
                "A/heavy.milk"
            ],
            "{table}"
        );
        assert!(lines[2].ends_with("A/light.milk"), "{table}");
        assert_eq!(lines[2].split_whitespace().nth(6), Some("-"), "{table}");
        assert_eq!(lines[2].split_whitespace().nth(7), Some("-"), "{table}");
    }

    #[test]
    fn a_preset_only_loaded_comes_last() {
        let mut p = Performance::default();
        p.loaded("A/broken.milk", Duration::from_millis(5));
        p.add("A/slow.milk", span(1, 1000), 30, 1920);
        let table = table(&p.all());
        assert!(
            table
                .lines()
                .nth(1)
                .is_some_and(|l| l.ends_with("A/slow.milk"))
        );
        assert!(
            table
                .lines()
                .nth(2)
                .is_some_and(|l| l.ends_with("A/broken.milk"))
        );
    }

    #[test]
    fn the_presets_measured_shortest_make_way() {
        let mut p = Performance::default();
        for i in 0..MAX_PRESETS {
            p.add(&format!("{i}.milk"), span(60, 17), 60, 1920);
        }
        p.add("0.milk", span(60, 17), 60, 1920);
        p.add("new.milk", span(60, 17), 60, 1920);
        let all = p.all();
        assert_eq!(all.len(), MAX_PRESETS);
        assert!(all.iter().any(|x| x.id == "0.milk"), "seen longest stays");
        assert!(all.iter().any(|x| x.id == "new.milk"));
    }
}

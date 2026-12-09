// SPDX-License-Identifier: GPL-3.0-only
//! Auto: with [`Settings::fps`](crate::Settings::fps) 0 the visualizer chooses the frame rate and the resolution of
//! every preset on its own, the best [`Level`] of the [`ladder`] the device holds with it.
//!
//! A [`Governor`] moves the preset on screen down when it falls behind its frame rate, and tries one level up when its
//! frames leave room for it. A preset below [`MIN_FPS`] even at the least level is too slow for the device: the order
//! passes over it from then on. The level each preset ends on is kept per device in an [`AutoMemory`] the host stores,
//! so that a heavy preset stutters at most the first time it is shown. On a device without a memory a short
//! [`Benchmark`] of three starter presets says where presets not seen yet start.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::performance::Span;

/// Sides Auto lowers the picture to at 30 fps, in pixels: as without HD, then 75 % and 50 % of that.
const SIDES: [u32; 3] = [1280, 960, 640];
/// Sides it lowers the picture to at 15 fps, for the GPUs of TV boxes.
const LEAST_SIDES: [u32; 2] = [480, 360];
/// Below this frame rate a preset at the least level is too slow to show.
pub(crate) const MIN_FPS: f32 = 10.0;
/// A preset below this share of its frame rate is behind.
const BEHIND: f32 = 0.9;
/// Seconds behind before a level down.
const DOWN_AFTER: f32 = 2.0;
/// The share of the next level's frame time a frame of it may take, as far as the present one tells, for a try at it.
const ROOM: f32 = 0.5;
/// Seconds with room before a try one level up.
const UP_AFTER: f32 = 10.0;
/// Presets remembered at most.
const MAX_REMEMBERED: usize = 5000;
/// The engine's way of drawing the levels in an [`AutoMemory`] were measured with. Raised when a change makes presets
/// much faster or slower, so that Auto measures them again; 1: lines drawn by the GPU; 2: GPU buffers reused across
/// frames and per-vertex code run for many vertices at once.
pub const RENDERER: u32 = 2;

/// The starter presets the benchmark renders, light, middling and heavy on a Fire TV, for [`BENCHMARK_SECONDS`] each.
pub(crate) const BENCHMARK: [&str; 3] = [
    "Waveform/Wire Flower/Geiss - Drift (1-02 Version).milk",
    "Supernova/Radiate/Bmelgren - Penultimate Neural Slipstream 2.milk",
    "Drawing/Trails Mirror/fiShbRaiN - witchcraft (metropolish remix) - test - tillex  - face melt.milk",
];
pub(crate) const BENCHMARK_SECONDS: f32 = 1.5;
/// The share of a level's frame time the benchmark's middling preset may take for presets to start at that level.
const BENCHMARK_ROOM: f32 = 0.8;

/// A step of the ladder: frames per second and the longest side of the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Level {
    pub(crate) fps: f32,
    /// `None`: the window's size.
    pub(crate) side: Option<u32>,
}

impl Level {
    /// The size of the picture in a window of `width` x `height`; the display scales it up.
    pub(crate) fn size(&self, width: u32, height: u32) -> (u32, u32) {
        Self::fit(width, height, self.side.unwrap_or(0))
    }

    /// `width` x `height` made smaller, in proportion, to at most `side` on the longest side (0: as it is).
    pub(crate) fn fit(width: u32, height: u32, side: u32) -> (u32, u32) {
        let longest = width.max(height);
        if side == 0 || longest <= side {
            return (width, height);
        }
        let scale = |n: u32| ((u64::from(n) * u64::from(side) / u64::from(longest)) as u32).max(1);
        (scale(width), scale(height))
    }

    fn pixels(&self, (width, height): (u32, u32)) -> f32 {
        let (w, h) = self.size(width, height);
        w as f32 * h as f32
    }
}

/// The levels from the best to the least, on a display running at `display_hz` (0: unknown, taken as 60): its rate
/// up to 60 fps, then 30 fps at the window's size and at the [`SIDES`], then 20 fps (24 where the display runs at a
/// multiple of it from 48 Hz up) and 15 fps at the smallest of them, then 15 fps at the [`LEAST_SIDES`]. Every rate
/// divides the display's evenly, so that every frame stands equally long. New levels go at the end: the memory keeps
/// indices.
pub(crate) fn ladder(display_hz: f32) -> Vec<Level> {
    let hz = if display_hz.is_finite() && display_hz >= 15.0 {
        display_hz
    } else {
        60.0
    };
    let near = |fps: f32| hz / (hz / fps).round().max(1.0);
    let film = (2..=6).any(|k| (hz - 24.0 * k as f32).abs() < 1.0);
    let least = SIDES.last().copied();
    let fifteen = near(15.0);
    let mut levels = vec![
        Level {
            fps: near(60.0),
            side: None,
        },
        Level {
            fps: near(30.0),
            side: None,
        },
    ];
    levels.extend(SIDES.map(|side| Level {
        fps: near(30.0),
        side: Some(side),
    }));
    levels.push(Level {
        fps: near(if film { 24.0 } else { 20.0 }),
        side: least,
    });
    levels.extend(
        [least]
            .into_iter()
            .chain(LEAST_SIDES.map(Some))
            .map(|side| Level { fps: fifteen, side }),
    );
    levels.dedup();
    levels
}

/// Level `index` of the ladder on a display of `display_hz`, for people: "30 fps, 960 px".
pub(crate) fn describe(display_hz: f32, index: usize) -> String {
    let ladder = ladder(display_hz);
    let Some(l) = ladder.get(index.min(ladder.len() - 1)) else {
        return String::new();
    };
    match l.side {
        Some(side) => format!("{:.0} fps, {side} px", l.fps),
        None => format!("{:.0} fps, the window's size", l.fps),
    }
}

/// What Auto found on a device, for the host to keep: the level of each preset, and where presets not seen yet start.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoMemory {
    /// The graphics adapter the levels hold for: on another one Auto starts anew.
    pub device: String,
    /// The [`RENDERER`] they were measured with: with another one Auto starts anew.
    pub renderer: u32,
    pub presets: BTreeMap<String, Remembered>,
    /// The level presets not seen yet start at, from the benchmark.
    pub start: Option<u8>,
}

/// The level of a preset, as an index into the ladder (0: the best).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Remembered {
    pub level: u8,
    /// The best level it may try: it fell behind at the one above.
    pub best: u8,
    /// Below [`MIN_FPS`] even at the least level: the order passes over it.
    pub slow: bool,
}

impl AutoMemory {
    /// Read what [`Self::to_json`] wrote; anything else is the memory of a new device.
    pub fn from_json(json: &str) -> Self {
        let mut m: Self = serde_json::from_str(json).unwrap_or_default();
        while m.presets.len() > MAX_REMEMBERED {
            m.presets.pop_last();
        }
        m
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Nothing measured on this device yet: the benchmark runs.
    pub(crate) fn is_new(&self) -> bool {
        self.start.is_none() && self.presets.is_empty()
    }

    /// The memory for `device`: this one, or a new one if it holds for another device or renderer.
    pub(crate) fn for_device(&mut self, device: &str) {
        if self.device != device || self.renderer != RENDERER {
            *self = Self {
                device: device.to_owned(),
                renderer: RENDERER,
                ..Self::default()
            };
        }
    }

    /// The presets too slow for this device.
    pub(crate) fn slow(&self) -> impl Iterator<Item = &String> {
        self.presets
            .iter()
            .filter(|(_, r)| r.slow)
            .map(|(id, _)| id)
    }

    fn remember(&mut self, id: &str, level: usize, best: usize, slow: bool) {
        if !self.presets.contains_key(id) && self.presets.len() >= MAX_REMEMBERED {
            return;
        }
        let byte = |n: usize| u8::try_from(n).unwrap_or(u8::MAX);
        self.presets.insert(
            id.to_owned(),
            Remembered {
                level: byte(level),
                best: byte(best),
                slow,
            },
        );
    }

    /// The level a preset not seen yet starts at: where most presets of this device stand, else the benchmark's, else
    /// the one of 30 fps at the window's size.
    fn start_level(&self, ladder: &[Level]) -> usize {
        let mut counts = BTreeMap::<u8, usize>::new();
        for r in self.presets.values() {
            *counts.entry(r.level).or_default() += 1;
        }
        let most = counts
            .into_iter()
            .max_by_key(|&(level, n)| (n, std::cmp::Reverse(level)))
            .map(|(level, _)| level);
        let start = most.or(self.start).map_or(1, usize::from);
        start.min(ladder.len() - 1)
    }
}

/// What the [`Governor`] makes of a second of frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Move {
    /// The preset on screen goes to this level.
    To(Level),
    /// The preset on screen is too slow for this device.
    TooSlow,
}

/// Moves the preset on screen up and down the ladder (see the module).
#[derive(Debug)]
pub(crate) struct Governor {
    ladder: Vec<Level>,
    id: String,
    level: usize,
    /// The best level the preset may try.
    best: usize,
    /// No more tries up in this showing: one waits for the next showing, as it changes the picture's size.
    settled: bool,
    /// Known as too slow already.
    slow: bool,
    /// Seconds behind, and seconds with room.
    behind: f32,
    room: f32,
    /// The CPU's time for a frame in this second so far, and the most a second took on average while counting room.
    cpu_sum: f32,
    cpu_frames: u32,
    cpu: f32,
    /// The most the GPU took for a frame while counting room.
    gpu: Option<f32>,
}

impl Governor {
    pub(crate) fn new(display_hz: f32) -> Self {
        Self {
            ladder: ladder(display_hz),
            id: String::new(),
            level: 1,
            best: 0,
            settled: false,
            slow: false,
            behind: 0.0,
            room: 0.0,
            cpu_sum: 0.0,
            cpu_frames: 0,
            cpu: 0.0,
            gpu: None,
        }
    }

    pub(crate) fn level(&self) -> Level {
        self.ladder[self.level]
    }

    /// Preset `id` comes on screen: its level.
    pub(crate) fn enter(&mut self, id: &str, memory: &AutoMemory) -> Level {
        let last = self.ladder.len() - 1;
        let r = memory.presets.get(id);
        self.level = r
            .map_or_else(
                || memory.start_level(&self.ladder),
                |r| usize::from(r.level),
            )
            .min(last);
        self.best = r.map_or(0, |r| usize::from(r.best)).min(self.level);
        self.slow = r.is_some_and(|r| r.slow);
        id.clone_into(&mut self.id);
        self.settled = false;
        self.behind = 0.0;
        self.restart_room();
        self.level()
    }

    /// The CPU took `secs` for a frame.
    pub(crate) fn cpu(&mut self, secs: f32) {
        self.cpu_sum += secs;
        self.cpu_frames += 1;
    }

    /// The GPU took `secs` for a frame.
    pub(crate) fn gpu(&mut self, secs: f32) {
        self.gpu = Some(self.gpu.map_or(secs, |g| g.max(secs)));
    }

    /// A second of frames in a window of `window` pixels: where the preset moves now, if it moves. `quiet`: just
    /// loaded or blending, which says nothing about the preset. A move is kept in `memory`.
    pub(crate) fn span(
        &mut self,
        span: &Span,
        quiet: bool,
        window: (u32, u32),
        memory: &mut AutoMemory,
    ) -> Option<Move> {
        let cpu = self.cpu_sum / self.cpu_frames.max(1) as f32;
        (self.cpu_sum, self.cpu_frames) = (0.0, 0);
        if quiet {
            self.behind = 0.0;
            self.restart_room();
            return None;
        }
        let level = self.level();
        let least = self.ladder.len() - 1;
        let behind = if self.level == least {
            MIN_FPS
        } else {
            BEHIND * level.fps
        };
        if span.fps() < behind {
            self.restart_room();
            self.behind += span.seconds;
            if self.behind < DOWN_AFTER || self.slow {
                return None;
            }
            self.behind = 0.0;
            if self.level == least {
                self.slow = true;
                memory.remember(&self.id, least, least, true);
                return Some(Move::TooSlow);
            }
            // As far down as its frames say at once, taking their time as the picture's pixels: on a slow device
            // a heavy preset would otherwise stutter down the ladder for many seconds.
            let reaches =
                |l: &Level| span.fps() * level.pixels(window) / l.pixels(window) >= BEHIND * l.fps;
            let from = self.level;
            self.level = (from + 1..least)
                .find(|&i| reaches(&self.ladder[i]))
                .unwrap_or(least);
            self.best = self.best.max(from + 1);
            memory.remember(&self.id, self.level, self.best, false);
            return Some(Move::To(self.level()));
        }
        self.behind = 0.0;
        if self.settled || self.level == 0 || self.level - 1 < self.best {
            return None;
        }
        self.cpu = self.cpu.max(cpu);
        let gpu = self.gpu?;
        let up = self.ladder[self.level - 1];
        let frame = self.cpu.max(gpu * up.pixels(window) / level.pixels(window));
        if frame >= ROOM / up.fps {
            self.restart_room();
            return None;
        }
        self.room += span.seconds;
        if self.room < UP_AFTER {
            return None;
        }
        self.restart_room();
        memory.remember(&self.id, self.level - 1, self.best, false);
        if up.side != level.side {
            self.settled = true;
            return None;
        }
        self.level -= 1;
        Some(Move::To(up))
    }

    fn restart_room(&mut self) {
        self.room = 0.0;
        self.cpu = 0.0;
        self.gpu = None;
    }

    /// The level presets not seen yet start at, from what the [`Benchmark`] measured in a window of `window` pixels:
    /// the best one at which its middling preset leaves room. `None` if it measured nothing.
    pub(crate) fn start_from(&self, benchmark: &Benchmark, window: (u32, u32)) -> Option<usize> {
        let (cpu, gpu) = benchmark.middling()?;
        let full = self.ladder[0].pixels(window);
        let fits = |l: &Level| cpu.max(gpu * l.pixels(window) / full) < BENCHMARK_ROOM / l.fps;
        Some(
            self.ladder
                .iter()
                .position(fits)
                .unwrap_or(self.ladder.len() - 1),
        )
    }
}

/// The CPU's and the GPU's time for the frames of each benchmark preset, rendered at the window's size.
#[derive(Debug, Default)]
pub(crate) struct Benchmark {
    pub(crate) presets: Vec<String>,
    /// The preset on screen, an index into `presets`.
    pub(crate) at: usize,
    costs: Vec<Vec<(f32, f32)>>,
}

impl Benchmark {
    /// The benchmark of the starter presets `has` has; `None` without any.
    pub(crate) fn new(has: impl Fn(&str) -> bool) -> Option<Self> {
        let presets: Vec<String> = BENCHMARK
            .into_iter()
            .filter(|id| has(id))
            .map(str::to_owned)
            .collect();
        (!presets.is_empty()).then(|| Self {
            costs: vec![Vec::new(); presets.len()],
            presets,
            at: 0,
        })
    }

    /// A frame of the preset on screen took `cpu` and `gpu` seconds.
    pub(crate) fn frame(&mut self, cpu: f32, gpu: f32) {
        if let Some(c) = self.costs.get_mut(self.at) {
            c.push((cpu, gpu));
        }
    }

    /// The median frame of the middling preset of all: the CPU's and the GPU's time.
    fn middling(&self) -> Option<(f32, f32)> {
        let median = |mut v: Vec<f32>| {
            v.sort_by(f32::total_cmp);
            v.get(v.len() / 2).copied()
        };
        let mut presets: Vec<(f32, f32)> = self
            .costs
            .iter()
            .filter_map(|c| {
                Some((
                    median(c.iter().map(|x| x.0).collect())?,
                    median(c.iter().map(|x| x.1).collect())?,
                ))
            })
            .collect();
        presets.sort_by(|a, b| a.0.max(a.1).total_cmp(&b.0.max(b.1)));
        presets.get(presets.len().saturating_sub(1) / 2).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(fps: f32, side: Option<u32>) -> Level {
        Level { fps, side }
    }

    fn second(fps: f32) -> Span {
        Span {
            seconds: 1.0,
            frames: fps as u32,
            longest: std::time::Duration::from_secs_f32(1.0 / fps.max(1.0)),
        }
    }

    const HD: (u32, u32) = (1920, 1080);

    #[test]
    fn the_ladder_divides_the_display_s_rate_evenly() {
        let at60 = ladder(60.0);
        assert_eq!(
            at60,
            [
                level(60.0, None),
                level(30.0, None),
                level(30.0, Some(1280)),
                level(30.0, Some(960)),
                level(30.0, Some(640)),
                level(20.0, Some(640)),
                level(15.0, Some(640)),
                level(15.0, Some(480)),
                level(15.0, Some(360)),
            ]
        );
        assert_eq!(ladder(0.0), at60);
        let fps = |hz| ladder(hz).iter().map(|l| l.fps).collect::<Vec<_>>();
        assert_eq!(
            fps(120.0),
            [60.0, 30.0, 30.0, 30.0, 30.0, 24.0, 15.0, 15.0, 15.0]
        );
        assert_eq!(fps(50.0)[..2], [50.0, 25.0]);
        assert_eq!(level(30.0, Some(960)).size(1920, 1080), (960, 540));
        assert_eq!(describe(60.0, 3), "30 fps, 960 px");
        assert_eq!(describe(60.0, 99), "15 fps, 360 px");
        assert_eq!(level(30.0, Some(1280)).size(720, 1280), (720, 1280));
    }

    #[test]
    fn a_preset_behind_goes_down_and_stays_below() {
        let mut memory = AutoMemory::default();
        let mut g = Governor::new(60.0);
        assert_eq!(g.enter("heavy", &memory), level(30.0, None));
        assert_eq!(g.span(&second(20.0), true, HD, &mut memory), None, "quiet");
        assert_eq!(g.span(&second(20.0), false, HD, &mut memory), None);
        assert_eq!(
            g.span(&second(20.0), false, HD, &mut memory),
            Some(Move::To(level(30.0, Some(1280))))
        );
        assert_eq!(
            memory.presets["heavy"],
            Remembered {
                level: 2,
                best: 2,
                slow: false
            }
        );
        // fast now, but it fell behind above: no try up
        for _ in 0..20 {
            g.cpu(0.001);
            g.gpu(0.001);
            assert_eq!(g.span(&second(30.0), false, HD, &mut memory), None);
        }
        // shown again, it starts where it stopped
        assert_eq!(g.enter("heavy", &memory), level(30.0, Some(1280)));
        // a new preset starts where most presets stand
        assert_eq!(g.enter("new", &memory), level(30.0, Some(1280)));
    }

    #[test]
    fn a_preset_with_room_tries_a_level_up() {
        let mut memory = AutoMemory::default();
        let mut g = Governor::new(60.0);
        g.enter("light", &memory);
        let mut moved = None;
        for s in 0..12 {
            g.cpu(0.002);
            if s % 2 == 0 {
                g.gpu(0.004);
            }
            moved = g.span(&second(30.0), false, HD, &mut memory);
            if moved.is_some() {
                assert_eq!(s, 9, "after 10 s");
                break;
            }
        }
        assert_eq!(moved, Some(Move::To(level(60.0, None))));
        assert_eq!(memory.presets["light"], Remembered::default());
        // too slow at 60: back down, for good
        g.span(&second(40.0), false, HD, &mut memory);
        assert_eq!(
            g.span(&second(40.0), false, HD, &mut memory),
            Some(Move::To(level(30.0, None)))
        );
        assert_eq!(
            memory.presets["light"],
            Remembered {
                level: 1,
                best: 1,
                slow: false
            }
        );
    }

    #[test]
    fn a_heavy_preset_goes_down_at_once_and_is_passed_over_below_10_fps() {
        let mut memory = AutoMemory::default();
        let mut g = Governor::new(60.0);
        g.enter("heavy", &memory);
        let mut seconds = |fps, n| {
            (0..n)
                .filter_map(|_| g.span(&second(fps), false, HD, &mut memory))
                .collect::<Vec<_>>()
        };
        // 5 fps at full HD: 30 fps at 640 px would hold if the frames took their time by pixel
        assert_eq!(seconds(5.0, 2), [Move::To(level(30.0, Some(640)))]);
        // they do not: no smaller picture holds 15 fps either
        assert_eq!(seconds(5.0, 2), [Move::To(level(15.0, Some(360)))]);
        assert_eq!(seconds(5.0, 2), [Move::TooSlow]);
        assert_eq!(seconds(5.0, 4), [], "once");
        assert_eq!(
            memory.presets["heavy"],
            Remembered {
                level: 8,
                best: 8,
                slow: true
            }
        );
        assert_eq!(memory.slow().collect::<Vec<_>>(), ["heavy"]);
        // it may still be shown by hand, at the least level
        assert_eq!(g.enter("heavy", &memory), level(15.0, Some(360)));
        assert_eq!(g.span(&second(5.0), false, HD, &mut memory), None);
        assert_eq!(g.span(&second(5.0), false, HD, &mut memory), None);
        // 12 fps at the least level is slow, not too slow
        memory.remember("middling", 8, 8, false);
        g.enter("middling", &memory);
        for _ in 0..5 {
            assert_eq!(g.span(&second(12.0), false, HD, &mut memory), None);
        }
        assert!(!memory.presets["middling"].slow);
    }

    #[test]
    fn a_try_at_a_larger_picture_waits_for_the_next_showing() {
        let mut memory = AutoMemory::default();
        memory.remember("p", 3, 0, false);
        let mut g = Governor::new(60.0);
        assert_eq!(g.enter("p", &memory), level(30.0, Some(960)));
        let mut moved = None;
        for _ in 0..12 {
            g.cpu(0.001);
            g.gpu(0.002);
            moved = moved.or(g.span(&second(30.0), false, HD, &mut memory));
        }
        assert_eq!(moved, None, "the size stays during the showing");
        assert_eq!(memory.presets["p"].level, 2);
        assert_eq!(g.enter("p", &memory), level(30.0, Some(1280)));
    }

    #[test]
    fn the_benchmark_s_middling_preset_sets_the_start() {
        let g = Governor::new(60.0);
        let mut b = Benchmark::new(|id| id != BENCHMARK[0]).expect("two presets");
        assert_eq!(b.presets.len(), 2);
        // The lighter of two counts. 15 ms at full HD: 30 fps at the window's size leaves room, 60 does not.
        for gpu in [0.014, 0.015, 0.016] {
            b.frame(0.002, gpu);
        }
        b.at = 1;
        for _ in 0..3 {
            b.frame(0.003, 0.080);
        }
        assert_eq!(g.start_from(&b, HD), Some(1));
        // A slow device: 80 ms at full HD needs the picture at 960. A preset too heavy even at the least level starts
        // there.
        let mut b = Benchmark::new(|_| true).expect("presets");
        for (at, gpu) in [0.060, 0.080, 0.300].into_iter().enumerate() {
            b.at = at;
            b.frame(0.002, gpu);
        }
        assert_eq!(g.start_from(&b, HD), Some(3));
        let mut b = Benchmark::new(|_| true).expect("presets");
        b.frame(0.002, 2.0);
        assert_eq!(g.start_from(&b, HD), Some(8));
        assert_eq!(
            g.start_from(&Benchmark::new(|_| true).expect("presets"), HD),
            None
        );
        let mut memory = AutoMemory {
            start: Some(4),
            ..AutoMemory::default()
        };
        let mut g = Governor::new(60.0);
        assert_eq!(g.enter("any", &memory), level(30.0, Some(640)));
        // another device forgets it all
        memory.for_device("other GPU");
        assert!(memory.is_new());
        memory.start = Some(4);
        memory.for_device("other GPU");
        assert_eq!(memory.start, Some(4));
        // and so does another renderer, which measured the presets of a memory made before it
        memory.renderer = RENDERER - 1;
        memory.for_device("other GPU");
        assert!(memory.is_new());
    }

    #[test]
    fn the_memory_reads_back_and_stays_bounded() {
        let mut m = AutoMemory {
            device: "GPU".into(),
            ..AutoMemory::default()
        };
        for i in 0..MAX_REMEMBERED + 3 {
            m.remember(&i.to_string(), 2, 1, i % 2 == 0);
        }
        assert_eq!(m.presets.len(), MAX_REMEMBERED);
        assert_eq!(AutoMemory::from_json(&m.to_json()), m);
        assert_eq!(AutoMemory::from_json("{broken"), AutoMemory::default());
        // a memory of before presets were too slow
        let old = AutoMemory::from_json(
            r#"{"device":"GPU","presets":{"p":{"level":2,"best":1}},"start":1}"#,
        );
        assert_eq!(
            old.presets["p"],
            Remembered {
                level: 2,
                best: 1,
                slow: false
            }
        );
    }
}

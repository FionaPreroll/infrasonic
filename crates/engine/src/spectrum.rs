// SPDX-License-Identifier: GPL-3.0-only
//! How loud the music is at each frequency, for pictures: the spectrum behind the equalizer curve and the
//! visualizer's waterfall.
//!
//! [`Spectrum`] keeps the last samples it was given (from a [`crate::scope::ScopeReader`], mixed to mono), and
//! [`Spectrum::analyze`] turns them into levels in dBFS for bands spaced evenly on a logarithmic scale from
//! [`LOWEST`] to [`HIGHEST`] Hz; a sine at full scale reads 0 dB. [`Ballistics`] makes levels rise fast and fall
//! slowly, the way a meter's needle moves, and holds their peaks.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

/// The frequency of the first band's lower edge, in Hz.
pub const LOWEST: f64 = 20.0;
/// The frequency of the last band's upper edge, in Hz.
pub const HIGHEST: f64 = 20_000.0;
/// The level of silence; no level is lower.
pub const FLOOR_DB: f32 = -120.0;
/// Most bands an analysis gives (a 4K screen is 3840 pixels across).
pub const MAX_BANDS: usize = 4096;
/// How long a peak stays before it falls, in seconds, and how fast it falls then, in dB per second.
const PEAK_HOLD: f32 = 1.5;
const PEAK_FALL: f32 = 12.0;

/// The analysis of one stream format.
pub struct Spectrum {
    fft: Arc<dyn RealToComplex<f32>>,
    /// Hann window, and the factor that makes a full-scale sine 0 dB under it.
    window: Vec<f32>,
    scale: f32,
    /// The last samples (mono) in a ring; `head` is the oldest.
    history: Vec<f32>,
    head: usize,
    input: Vec<f32>,
    output: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    power: Vec<f32>,
    /// Edges of each band, in FFT bins (fractional).
    bands: Vec<(f32, f32)>,
}

impl std::fmt::Debug for Spectrum {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spectrum")
            .field("size", &self.window.len())
            .field("bands", &self.bands.len())
            .finish()
    }
}

impl Spectrum {
    /// An analysis of audio at `sample_rate` into `bands` bands (at most [`MAX_BANDS`]). The window is about a sixth
    /// of a second (8192 samples at 48 kHz): fine enough for the lowest octave, quick enough for the picture.
    pub fn new(sample_rate: u32, bands: usize) -> Self {
        let size = (sample_rate as usize / 6)
            .next_power_of_two()
            .clamp(1024, 32_768);
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(size);
        let window: Vec<f32> = (0..size)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos())
            .collect();
        let sum: f32 = window.iter().sum();
        let bins_per_hz = size as f64 / f64::from(sample_rate.max(1));
        let n = bands.clamp(1, MAX_BANDS);
        let edge = |i: usize| LOWEST * (HIGHEST / LOWEST).powf(i as f64 / n as f64) * bins_per_hz;
        Self {
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            power: vec![0.0; size / 2 + 1],
            fft,
            window,
            scale: (2.0 / sum).powi(2),
            history: vec![0.0; size],
            head: 0,
            bands: (0..n)
                .map(|i| (edge(i) as f32, edge(i + 1) as f32))
                .collect(),
        }
    }

    pub fn bands(&self) -> usize {
        self.bands.len()
    }

    /// Take `samples` (interleaved, whole frames of `channels`), mixed to mono.
    pub fn push(&mut self, samples: &[f32], channels: usize) {
        let channels = channels.max(1);
        let frames = samples.len() / channels;
        // Only the last window's worth counts.
        let skip = frames.saturating_sub(self.history.len());
        for frame in samples.chunks_exact(channels).skip(skip) {
            self.history[self.head] = frame.iter().sum::<f32>() / channels as f32;
            self.head = (self.head + 1) % self.history.len();
        }
    }

    /// Levels of the last window, in dBFS, one per band from low to high: the strongest frequency in a band, or
    /// between the two nearest frequencies of the analysis where a band is narrower than their spacing. Bands above
    /// half the sample rate read [`FLOOR_DB`].
    pub fn analyze(&mut self, levels: &mut Vec<f32>) {
        let (newer, older) = self.history.split_at(self.head);
        for ((x, s), w) in self
            .input
            .iter_mut()
            .zip(older.iter().chain(newer))
            .zip(&self.window)
        {
            *x = s * w;
        }
        // The buffers come from the plan, so their lengths are right.
        let _ = self
            .fft
            .process_with_scratch(&mut self.input, &mut self.output, &mut self.scratch);
        for (p, c) in self.power.iter_mut().zip(&self.output) {
            *p = c.norm_sqr() * self.scale;
        }
        let last = (self.power.len() - 1) as f32;
        levels.clear();
        levels.extend(self.bands.iter().map(|&(lo, hi)| {
            let power = if lo >= last {
                0.0
            } else if hi - lo < 1.0 {
                let at = (lo * hi).sqrt().min(last);
                let i = at as usize;
                let next = self.power[(i + 1).min(self.power.len() - 1)];
                self.power[i] + (next - self.power[i]) * at.fract()
            } else {
                let to = (hi.round() as usize).min(self.power.len() - 1);
                self.power[lo.round() as usize..=to]
                    .iter()
                    .fold(0.0f32, |a, &b| a.max(b))
            };
            db(power)
        }));
    }
}

fn db(power: f32) -> f32 {
    if power > 0.0 {
        (10.0 * power.log10()).max(FLOOR_DB)
    } else {
        FLOOR_DB
    }
}

/// Levels that follow the analysis smoothly, and their peaks.
#[derive(Debug, Default, Clone)]
pub struct Ballistics {
    levels: Vec<f32>,
    peaks: Vec<f32>,
    /// Seconds since each peak was reached.
    ages: Vec<f32>,
}

impl Ballistics {
    /// Follow `now` (in dB) for `seconds`: levels fall towards it with the time constant `smoothing` (in seconds)
    /// and rise four times as fast; peaks hold [`PEAK_HOLD`] seconds and then fall [`PEAK_FALL`] dB a second.
    pub fn update(&mut self, now: &[f32], seconds: f32, smoothing: f32) {
        if self.levels.len() != now.len() {
            self.levels = now.to_vec();
            self.peaks = now.to_vec();
            self.ages = vec![0.0; now.len()];
            return;
        }
        let seconds = seconds.max(0.0);
        let fall = 1.0 - (-seconds / smoothing.max(1e-3)).exp();
        let rise = 1.0 - (-4.0 * seconds / smoothing.max(1e-3)).exp();
        for (((level, peak), age), &target) in self
            .levels
            .iter_mut()
            .zip(&mut self.peaks)
            .zip(&mut self.ages)
            .zip(now)
        {
            let k = if target > *level { rise } else { fall };
            *level += (target - *level) * k;
            *age += seconds;
            if *level >= *peak {
                *peak = *level;
                *age = 0.0;
            } else if *age > PEAK_HOLD {
                *peak = (*peak - PEAK_FALL * seconds).max(*level);
            }
        }
    }

    pub fn levels(&self) -> &[f32] {
        &self.levels
    }

    pub fn peaks(&self) -> &[f32] {
        &self.peaks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn sine(freq: f64, amplitude: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| {
                amplitude * (std::f64::consts::TAU * freq * i as f64 / f64::from(RATE)).sin() as f32
            })
            .collect()
    }

    /// The band whose range holds `freq`.
    fn band_of(bands: usize, freq: f64) -> usize {
        ((freq / LOWEST).ln() / (HIGHEST / LOWEST).ln() * bands as f64) as usize
    }

    fn levels_of(samples: &[f32], channels: usize, rate: u32, bands: usize) -> Vec<f32> {
        let mut s = Spectrum::new(rate, bands);
        s.push(samples, channels);
        let mut levels = Vec::new();
        s.analyze(&mut levels);
        assert_eq!(levels.len(), bands);
        levels
    }

    #[test]
    fn a_full_scale_sine_reads_0_db_at_its_frequency_only() {
        for freq in [40.0, 1000.0, 12_345.0] {
            let levels = levels_of(&sine(freq, 1.0, 16_384), 1, RATE, 256);
            let at = levels[band_of(256, freq)];
            assert!((-3.0..=0.5).contains(&at), "{freq} Hz reads {at} dB");
            let octave_off = if freq > 100.0 { freq / 4.0 } else { freq * 4.0 };
            let off = levels[band_of(256, octave_off)];
            assert!(
                off < -70.0,
                "{octave_off} Hz reads {off} dB next to {freq} Hz"
            );
        }
    }

    #[test]
    fn quieter_and_mixed_to_mono() {
        // -20 dB in the left channel only: -26 dB in mono.
        let left = sine(1000.0, 0.1, 16_384);
        let stereo: Vec<f32> = left.iter().flat_map(|&l| [l, 0.0]).collect();
        let level = levels_of(&stereo, 2, RATE, 256)[band_of(256, 1000.0)];
        assert!((level + 26.0).abs() < 1.5, "{level} dB");
    }

    #[test]
    fn silence_and_bands_above_half_the_rate_read_the_floor() {
        assert!(
            levels_of(&[0.0; 4096], 1, RATE, 64)
                .iter()
                .all(|&l| l == FLOOR_DB)
        );
        // At 22.05 kHz nothing above 11 kHz exists.
        let mut x = 1u32;
        let noise: Vec<f32> = (0..16_384)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as f32 / u32::MAX as f32 - 0.5
            })
            .collect();
        let levels = levels_of(&noise, 1, 22_050, 64);
        assert!(levels[band_of(64, 5000.0)] > -60.0);
        assert_eq!(levels[band_of(64, 15_000.0)], FLOOR_DB);
    }

    #[test]
    fn only_the_last_window_counts() {
        let mut s = Spectrum::new(RATE, 128);
        s.push(&sine(100.0, 1.0, 20_000), 1);
        s.push(&sine(5000.0, 1.0, 20_000), 1);
        let mut levels = Vec::new();
        s.analyze(&mut levels);
        assert!(levels[band_of(128, 100.0)] < -70.0);
        assert!(levels[band_of(128, 5000.0)] > -3.0);
    }

    #[test]
    fn levels_rise_fast_fall_slowly_and_peaks_hold() {
        let mut b = Ballistics::default();
        b.update(&[-60.0], 0.0, 0.2);
        b.update(&[0.0], 0.1, 0.2);
        let risen = b.levels()[0];
        assert!(risen > -10.0, "rose to {risen}");
        b.update(&[-60.0], 0.1, 0.2);
        let fallen = b.levels()[0];
        assert!(fallen < risen && fallen > -40.0, "fell to {fallen}");
        let peak = b.peaks()[0];
        assert_eq!(peak, risen);
        for _ in 0..10 {
            b.update(&[-60.0], 0.1, 0.2);
        }
        assert_eq!(b.peaks()[0], peak, "held for {PEAK_HOLD} s");
        for _ in 0..10 {
            b.update(&[-60.0], 0.1, 0.2);
        }
        assert!(b.peaks()[0] < peak - 5.0, "then falls");
        assert!(b.peaks()[0] >= b.levels()[0]);
    }
}

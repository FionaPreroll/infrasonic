// SPDX-License-Identifier: GPL-3.0-only
//! The engine's hot paths, each fed one second of stereo music: decoding every format of the test music, resampling,
//! the equalizer, the time stretch and the spectrum. `cargo bench -p infrasonic-engine`; the throughput is in audio
//! frames, so 44.1 Kelem/s is real time.

use std::hint::black_box;
use std::io::Cursor;
use std::path::Path;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use infrasonic_engine::Equalizer;
use infrasonic_engine::convert::RateConverter;
use infrasonic_engine::decode::TrackDecoder;
use infrasonic_engine::eq::{BANDS, EqProcessor};
use infrasonic_engine::spectrum::Spectrum;
use infrasonic_engine::tempo::Tempo;

const RATE: u32 = 44_100;

/// One second of stereo: two tones, a beat and a little noise.
fn music() -> Vec<f32> {
    let mut noise = 0x2545_f491_u32;
    (0..RATE)
        .flat_map(|i| {
            let t = i as f32 / RATE as f32;
            let beat = (-(t * 2.0).fract() * 30.0).exp() * (t * 60.0 * std::f32::consts::TAU).sin();
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let n = (noise as f32 / u32::MAX as f32 - 0.5) * 0.05;
            let l = 0.3 * (t * 440.0 * std::f32::consts::TAU).sin() + 0.4 * beat + n;
            let r = 0.3 * (t * 660.0 * std::f32::consts::TAU).sin() + 0.4 * beat - n;
            [l, r]
        })
        .collect()
}

fn decode(c: &mut Criterion) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/gapless");
    let mut group = c.benchmark_group("decode");
    for format in ["flac", "mp3", "ogg", "opus", "m4a"] {
        let bytes =
            std::fs::read(dir.join(format).join(format!("part1.{format}"))).expect("test music");
        // every part holds 88200 frames
        group.throughput(Throughput::Elements(88_200));
        group.bench_function(format, |b| {
            b.iter(|| {
                let mut d = TrackDecoder::open(Box::new(Cursor::new(bytes.clone())), Some(format))
                    .expect("open");
                let mut samples = 0;
                while let Some(chunk) = d.next_chunk().expect("decode") {
                    samples += chunk.samples.len();
                }
                black_box(samples)
            });
        });
    }
}

fn process(c: &mut Criterion) {
    let pcm = music();
    let mut group = c.benchmark_group("process");
    group.throughput(Throughput::Elements(u64::from(RATE)));
    group.bench_function("resample_44100_48000", |b| {
        let mut out = Vec::new();
        let mut converter = RateConverter::new(RATE, 48_000, 2).expect("converter");
        b.iter(|| {
            out.clear();
            for block in pcm.chunks(1024 * 2) {
                converter.process(block, &mut out);
            }
            black_box(out.len())
        });
    });
    group.bench_function("equalizer", |b| {
        let gains: Vec<f32> = (0..BANDS.len()).map(|i| i as f32 - 5.0).collect();
        let mut eq = EqProcessor::new(Some(&Equalizer::new(-3.0, &gains)), RATE, 2);
        let mut buf = pcm.clone();
        b.iter(|| {
            buf.copy_from_slice(&pcm);
            for block in buf.chunks_mut(1024 * 2) {
                eq.process(block);
            }
            black_box(buf[0])
        });
    });
    group.bench_function("tempo_1.25", |b| {
        let mut tempo = Tempo::new(RATE, 2);
        tempo.set_speed(1.25);
        let mut out = vec![0.0; 1024 * 2];
        b.iter(|| {
            let mut at = 0;
            while at < pcm.len() {
                tempo.fill(&mut out, |buf, frames| {
                    let n = (frames * 2).min(pcm.len() - at);
                    buf.extend_from_slice(&pcm[at..at + n]);
                    at += n;
                    n / 2
                });
            }
            black_box(out[0])
        });
    });
    // the spectrum of the app's bars and the visualizer's waterfall: a block, then an analysis, 60 times a second
    group.bench_function("spectrum_60fps", |b| {
        let mut spectrum = Spectrum::new(RATE, 64);
        let mut levels = Vec::new();
        b.iter(|| {
            for block in pcm.chunks(RATE as usize / 60 * 2) {
                spectrum.push(block, 2);
                spectrum.analyze(&mut levels);
            }
            black_box(levels[0])
        });
    });
}

criterion_group!(benches, decode, process);
criterion_main!(benches);

// SPDX-License-Identifier: GPL-3.0-only
//! The preset bench: every preset of the given collections rendered off screen with the same music, timed, one line
//! of CSV per preset. `scripts/preset-bench.sh` runs it on the app's starter presets or the full collection.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use infrasonic_visualizer::bench::{Bench, Options, Stats, Timing};
use infrasonic_visualizer::{Archive, Collections, OSCILLOSCOPE, WATERFALL};

/// Render presets off screen and time them. CSV on standard output (or --out), the slowest on standard error.
#[derive(Debug, Parser)]
struct Args {
    /// Preset collections: directories with `presets/`, or ZIP archives. Default: the app's starter presets.
    collections: Vec<PathBuf>,
    /// Picture size, WIDTHxHEIGHT.
    #[arg(long, default_value = "1280x720")]
    size: String,
    /// The frame rate the presets are told; the bench renders as fast as it can.
    #[arg(long, default_value_t = 60)]
    fps: u32,
    /// Frames measured per preset.
    #[arg(long, default_value_t = 240)]
    frames: u32,
    /// Seconds of the blend from the preset before, as in the app; it runs before the measured frames.
    #[arg(long, default_value_t = 2.5)]
    transition: f64,
    /// Prepare each preset before its load (prepare_ms), as the app does outside the browser while the preset before
    /// plays; then load_ms and first_ms are what is left for the switch.
    #[arg(long)]
    ahead: bool,
    /// Only presets whose id contains this.
    #[arg(long)]
    filter: Option<String>,
    /// At most this many presets, spread evenly over the collection.
    #[arg(long)]
    limit: Option<usize>,
    /// Graphics backend: vulkan, metal, dx12, gl or all.
    #[arg(long, default_value = "all")]
    backend: String,
    /// Write the CSV here instead of standard output.
    #[arg(long)]
    out: Option<PathBuf>,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let (width, height) = args
        .size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .ok_or("--size is WIDTHxHEIGHT")?;
    let backends = match args.backend.as_str() {
        "vulkan" => wgpu::Backends::VULKAN,
        "metal" => wgpu::Backends::METAL,
        "dx12" => wgpu::Backends::DX12,
        "gl" => wgpu::Backends::GL,
        "all" => wgpu::Backends::all(),
        other => return Err(format!("unknown backend {other}")),
    };
    let collections = collections(&args.collections)?;
    let mut ids: Vec<String> = [OSCILLOSCOPE, WATERFALL]
        .into_iter()
        .chain(collections.ids())
        .filter(|id| args.filter.as_ref().is_none_or(|f| id.contains(f.as_str())))
        .map(String::from)
        .collect();
    if let Some(limit) = args.limit.filter(|&l| l > 0 && l < ids.len()) {
        let step = ids.len() as f64 / limit as f64;
        ids = (0..limit)
            .map(|i| ids[(i as f64 * step) as usize].clone())
            .collect();
    }
    let options = Options {
        width,
        height,
        transition_seconds: args.transition,
        // the blend and half a second more
        warmup: ((args.transition + 0.5) * f64::from(args.fps)).ceil() as u32,
        frames: args.frames,
        fps: args.fps,
        ahead: args.ahead,
    };
    let mut bench = Bench::new(backends, collections, options)?;
    eprintln!(
        "{} presets at {width}x{height} on {}{}",
        ids.len(),
        bench.adapter(),
        if bench.has_timestamps() {
            ""
        } else {
            ", no timestamp queries: gpu_ms stays empty"
        }
    );
    let mut out: Box<dyn Write> = match &args.out {
        Some(path) => Box::new(std::fs::File::create(path).map_err(|e| e.to_string())?),
        None => Box::new(std::io::stdout()),
    };
    let w =
        |out: &mut Box<dyn Write>, line: String| writeln!(out, "{line}").map_err(|e| e.to_string());
    w(
        &mut out,
        "preset,fps,prepare_ms,load_ms,first_ms,warmup_max_ms,cpu_ms,cpu_p95_ms,wall_ms,wall_p95_ms,gpu_ms,gpu_p95_ms,error".into(),
    )?;
    let mut done = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        let quoted = format!("\"{}\"", id.replace('"', "\"\""));
        match bench.run(id) {
            Ok(t) => {
                eprintln!("{}/{} {:6.1} fps  {id}", i + 1, ids.len(), fps(&t));
                w(&mut out, format!("{quoted},{}", row(&t)))?;
                done.push((fps(&t), id));
            }
            Err(e) => {
                eprintln!("{}/{} failed: {id}: {e}", i + 1, ids.len());
                w(
                    &mut out,
                    format!("{quoted},,,,,,,,,,,,\"{}\"", e.replace('"', "'")),
                )?;
            }
        }
    }
    done.sort_by(|a, b| a.0.total_cmp(&b.0));
    eprintln!("\nslowest:");
    for (fps, id) in done.iter().take(10) {
        eprintln!("{fps:7.1} fps  {id}");
    }
    Ok(())
}

/// The frames per second the device reaches where CPU and GPU work side by side: the slower of the two sets them.
fn fps(t: &Timing) -> f64 {
    let gpu = t.gpu.unwrap_or(t.wall);
    1000.0 / t.cpu.mean.max(gpu.mean).max(1e-3)
}

fn row(t: &Timing) -> String {
    let ms = |d: std::time::Duration| format!("{:.2}", d.as_secs_f64() * 1e3);
    let stats =
        |s: Option<Stats>| s.map_or_else(|| ",".into(), |s| format!("{:.3},{:.3}", s.mean, s.p95));
    format!(
        "{:.1},{},{},{},{},{},{},{},",
        fps(t),
        t.prepare.map_or_else(String::new, ms),
        ms(t.load),
        ms(t.first),
        ms(t.warmup_max),
        stats(Some(t.cpu)),
        stats(Some(t.wall)),
        stats(t.gpu),
    )
}

fn collections(paths: &[PathBuf]) -> Result<Collections, String> {
    if paths.is_empty() {
        let starter = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../android/app/src/main/assets/visualizer");
        return Ok(Collections::new(&[starter], Vec::new()));
    }
    let (mut dirs, mut archives) = (Vec::new(), Vec::new());
    for path in paths {
        if path.is_dir() {
            dirs.push(path.clone());
        } else {
            let archive =
                Archive::open_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
            archives.push(Arc::new(archive));
        }
    }
    Ok(Collections::new(&dirs, archives))
}

// SPDX-License-Identifier: GPL-3.0-only
//! Helpers for tests against real servers.
//!
//! Run `scripts/e2e-servers.sh cargo test -p infrasonic-e2e`; the script starts Navidrome and
//! gonic in Docker and sets `INFRASONIC_E2E_SERVERS=name=url;name=url`. Without that variable
//! every test returns early, so `cargo test --workspace` works without Docker.

use std::sync::Arc;

pub mod hostile;

use infrasonic_engine::output::{NullOutputFactory, OutputSpec};
use infrasonic_subsonic::{Auth, Client};
use parking_lot::Mutex;

/// A server under test.
#[derive(Debug, Clone)]
pub struct Server {
    pub name: String,
    pub url: String,
}

impl Server {
    /// A client logged in as the admin user both test servers start with.
    pub fn client(&self) -> Client {
        Client::new(&self.url, self.auth()).expect("client")
    }

    pub fn auth(&self) -> Auth {
        Auth::Token {
            username: "admin".into(),
            password: "admin".into(),
        }
    }

    pub fn profile(&self) -> infrasonic_core::Profile {
        infrasonic_core::Profile {
            url: self.url.clone(),
            username: "admin".into(),
            password: Some("admin".into()),
            ..Default::default()
        }
    }
}

/// Servers from `INFRASONIC_E2E_SERVERS`. Empty if unset.
pub fn servers() -> Vec<Server> {
    let Ok(v) = std::env::var("INFRASONIC_E2E_SERVERS") else {
        eprintln!("INFRASONIC_E2E_SERVERS not set; skipping end-to-end test");
        return Vec::new();
    };
    v.split(';')
        .filter_map(|s| s.split_once('='))
        .map(|(n, u)| Server {
            name: n.trim().to_string(),
            url: u.trim().to_string(),
        })
        .collect()
}

/// Output format used by the tests.
pub const SPEC: OutputSpec = OutputSpec {
    sample_rate: 44_100,
    channels: 2,
};

/// A null output running `speed` times faster than real time.
pub fn null_output(speed: f64) -> Box<NullOutputFactory> {
    Box::new(NullOutputFactory::new(SPEC, speed))
}

/// A null output that records the samples.
pub fn capturing_output(speed: f64) -> (Box<NullOutputFactory>, Arc<Mutex<Vec<f32>>>) {
    let cap = Arc::new(Mutex::new(Vec::new()));
    (
        Box::new(NullOutputFactory::new(SPEC, speed).with_capture(cap.clone())),
        cap,
    )
}

/// Names of the synthetic library in `testdata/music`.
pub mod library {
    pub const ARTISTS: [&str; 3] = [
        "Black Noise Collective",
        "Infrasonic Test Ensemble",
        "The Codec Quartet",
    ];
    pub const SONGS: usize = 9;
    pub const FORMATS_ALBUM: &str = "Formats Live";
    pub const SINE_ALBUM: &str = "Sine Studies";
}

/// What every soak test shares: how long it runs, the seed that replays it, random choices and the process's
/// memory and threads, which must stay flat.
pub mod soak {
    use std::time::{Duration, Instant};

    /// Seconds from `INFRASONIC_SOAK_SECS` and the seed from `INFRASONIC_SOAK_SEED` (else the time); `None`
    /// without the first, and the soak test returns early.
    pub fn from_env() -> Option<(u64, u64)> {
        let Some(secs) = std::env::var("INFRASONIC_SOAK_SECS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
        else {
            eprintln!("INFRASONIC_SOAK_SECS not set; skipping soak test");
            return None;
        };
        let seed = std::env::var("INFRASONIC_SOAK_SEED")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(1)
            });
        Some((secs, seed))
    }

    /// Small deterministic PRNG (xorshift64*), so that a seed replays a run.
    #[derive(Debug)]
    pub struct Rng(u64);

    impl Rng {
        pub fn new(seed: u64) -> Self {
            Self(seed | 1)
        }
        pub fn next_u64(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        pub fn below(&mut self, n: usize) -> usize {
            (self.next_u64() % n.max(1) as u64) as usize
        }
        pub fn unit(&mut self) -> f64 {
            (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// Resident memory in KiB and thread count of this process (Linux only).
    pub fn process_stats() -> Option<(u64, u64)> {
        let s = std::fs::read_to_string("/proc/self/status").ok()?;
        let field = |name: &str| {
            s.lines()
                .find_map(|l| l.strip_prefix(name))
                .and_then(|v| v.split_whitespace().next())
                .and_then(|v| v.parse().ok())
        };
        Some((field("VmRSS:")?, field("Threads:")?))
    }

    /// Memory and threads after a warm-up, against those at the end.
    #[derive(Debug)]
    pub struct Growth {
        start: Instant,
        warmup: Duration,
        baseline: Option<(u64, u64)>,
        pub peak_threads: u64,
    }

    impl Growth {
        /// For a run of `secs`: the baseline is taken after a tenth of it (5 s to 2 min).
        pub fn new(secs: u64) -> Self {
            Self {
                start: Instant::now(),
                warmup: Duration::from_secs((secs / 10).clamp(5, 120)),
                baseline: None,
                peak_threads: 0,
            }
        }

        /// Look at the process now.
        pub fn sample(&mut self) {
            if let Some((rss, threads)) = process_stats() {
                self.peak_threads = self.peak_threads.max(threads);
                if self.baseline.is_none() && self.start.elapsed() > self.warmup {
                    self.baseline = Some((rss, threads));
                }
            }
        }

        /// Panic if memory grew by more than `rss_kib` or threads by more than eight since the baseline.
        pub fn check(&self, name: &str, rss_kib: u64) {
            let end = process_stats();
            eprintln!(
                "{name}: baseline {:?}, end {end:?}, peak threads {}",
                self.baseline, self.peak_threads
            );
            if let (Some((rss0, threads0)), Some((rss1, threads1))) = (self.baseline, end) {
                // Loader threads come and go; a steady growth means a leak.
                assert!(
                    threads1 <= threads0 + 8,
                    "{name}: threads {threads0} -> {threads1}"
                );
                assert!(
                    rss1 <= rss0 + rss_kib,
                    "{name}: RSS {rss0} KiB -> {rss1} KiB"
                );
            }
        }
    }
}

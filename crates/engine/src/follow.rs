// SPDX-License-Identifier: GPL-3.0-only
//! Following a track that plays elsewhere: a TV the phone plays on. A [`Follower`] decodes the same track here,
//! without output, and hands its samples to a [`Scope`] as the other device plays them, so that the visualizer shows
//! it as if it played here. The host tells it what plays and where ([`Follower::follow`]), on every change and now
//! and then besides; between those it runs on its own clock and seeks when it is further off than [`MAX_DRIFT`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

use crate::decode::TrackDecoder;
use crate::output::OutputSpec;
use crate::scope::Scope;
use crate::{SourceProvider, Track};

/// How often the follower hands over what was heard since.
const TICK: Duration = Duration::from_millis(20);
/// How far the follower may be from the position it was told before it seeks: more than the jitter of the reports.
pub const MAX_DRIFT: f64 = 0.3;

/// What plays elsewhere: `track` at `position` seconds `at` this moment, playing or not.
#[derive(Debug, Clone)]
struct Playing {
    track: Track,
    position: f64,
    playing: bool,
    at: Instant,
}

impl Playing {
    /// The position heard at `now`.
    fn heard(&self, now: Instant) -> f64 {
        if self.playing {
            self.position + now.saturating_duration_since(self.at).as_secs_f64()
        } else {
            self.position
        }
    }
}

/// Decodes a track that plays elsewhere into a scope, in time with it. Dropping it stops it.
#[derive(Debug)]
pub struct Follower {
    tx: Sender<Playing>,
}

impl Follower {
    /// A follower that opens tracks with `provider` and feeds `scope`.
    pub fn new(scope: Arc<Scope>, provider: Arc<dyn SourceProvider>) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        // Not joined when dropped: a read of a stream that has not arrived yet may block for a while, and the host
        // must not wait for it. The thread ends at its next turn.
        let spawned = std::thread::Builder::new()
            .name("infrasonic-follow".into())
            .spawn(move || run(&rx, &scope, &*provider));
        if let Err(e) = spawned {
            tracing::warn!("cannot start following: {e}");
        }
        Self { tx }
    }

    /// `track` plays elsewhere, at `position` seconds now; paused unless `playing`.
    pub fn follow(&self, track: Track, position: f64, playing: bool) {
        let _ = self.tx.send(Playing {
            track,
            position: if position.is_finite() {
                position.max(0.0)
            } else {
                0.0
            },
            playing,
            at: Instant::now(),
        });
    }
}

/// The track being decoded, and how far.
struct Decoding {
    id: String,
    decoder: Option<TrackDecoder>,
    /// Seconds of the track decoded so far, and the samples decoded but not heard yet (from `position` on).
    position: f64,
    pending: Vec<f32>,
    spec: OutputSpec,
}

fn run(rx: &Receiver<Playing>, scope: &Scope, provider: &dyn SourceProvider) {
    let mut playing: Option<Playing> = None;
    let mut decoding: Option<Decoding> = None;
    loop {
        match rx.recv_timeout(TICK) {
            Ok(p) => playing = Some(rx.try_iter().last().unwrap_or(p)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let Some(p) = &playing else { continue };
        if decoding.as_ref().is_none_or(|d| d.id != p.track.id) {
            decoding = Some(open(provider, &p.track));
        }
        if let Some(d) = &mut decoding
            && p.playing
        {
            feed(d, p.heard(Instant::now()), scope);
        }
    }
}

/// Open `track` for decoding; without a decoder if it cannot be opened (it is not tried again until another track).
fn open(provider: &dyn SourceProvider, track: &Track) -> Decoding {
    let decoder = provider
        .open(track)
        .and_then(|source| TrackDecoder::open(source, track.format_hint()))
        .inspect_err(|e| tracing::warn!("cannot follow {}: {e}", track.title))
        .ok();
    let spec = decoder.as_ref().map_or(
        OutputSpec {
            sample_rate: 48_000,
            channels: 2,
        },
        |d| OutputSpec {
            sample_rate: d.sample_rate().max(1),
            channels: d.channels().max(1),
        },
    );
    Decoding {
        id: track.id.clone(),
        decoder,
        position: 0.0,
        pending: Vec::new(),
        spec,
    }
}

/// Hand `scope` the samples of `d` up to `heard` seconds, seeking first if `d` is too far from it.
fn feed(d: &mut Decoding, heard: f64, scope: &Scope) {
    let Some(decoder) = &mut d.decoder else {
        return;
    };
    if (d.position - heard).abs() > MAX_DRIFT {
        d.pending.clear();
        d.position = match decoder.seek(heard) {
            Ok(at) => at,
            Err(e) => {
                tracing::debug!("following: cannot seek to {heard:.1} s: {e}");
                d.decoder = None;
                return;
            }
        };
    }
    let channels = d.spec.channels;
    let rate = f64::from(d.spec.sample_rate);
    let mut out = Vec::new();
    while d.position < heard {
        if d.pending.is_empty() {
            match decoder.next_chunk() {
                Ok(Some(chunk)) => {
                    if chunk.channels != channels || chunk.rate != d.spec.sample_rate {
                        d.spec = OutputSpec {
                            sample_rate: chunk.rate.max(1),
                            channels: chunk.channels.max(1),
                        };
                        return;
                    }
                    d.pending.extend_from_slice(chunk.samples);
                }
                Ok(None) => return,
                Err(e) => {
                    tracing::debug!("following: {e}");
                    d.decoder = None;
                    return;
                }
            }
        }
        // the frames heard by now, at most those decoded
        let frames =
            (((heard - d.position) * rate).ceil() as usize).min(d.pending.len() / channels);
        out.extend(d.pending.drain(..frames * channels));
        d.position += frames as f64 / rate;
        if frames == 0 {
            break;
        }
    }
    if !out.is_empty() {
        if scope.format() != Some(d.spec) {
            scope.set_format(d.spec);
        }
        scope.feed(&out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Error, MediaSource};

    fn song() -> (Track, std::path::PathBuf) {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/music/The Codec Quartet/Formats Live (2025)/01 - MP3 Song.mp3");
        let track = Track {
            id: "mp3".into(),
            suffix: Some("mp3".into()),
            ..Track::default()
        };
        (track, path)
    }

    fn provider(path: std::path::PathBuf) -> Arc<dyn SourceProvider> {
        Arc::new(move |_: &Track| -> Result<Box<dyn MediaSource>, Error> {
            Ok(Box::new(
                std::fs::File::open(&path).map_err(|e| Error::Source(e.to_string()))?,
            ))
        })
    }

    /// Read what reaches `reader` within `wait`, and its format.
    fn heard(
        scope: &Scope,
        reader: &mut crate::scope::ScopeReader,
        wait: Duration,
    ) -> (usize, Option<OutputSpec>) {
        let end = Instant::now() + wait;
        let mut samples = Vec::new();
        let mut n = 0;
        while Instant::now() < end {
            samples.clear();
            n += reader.read(&mut samples);
            std::thread::sleep(Duration::from_millis(10));
        }
        (n, scope.format())
    }

    #[test]
    fn the_scope_gets_the_track_as_it_is_heard_elsewhere() {
        let (track, path) = song();
        let scope = Scope::new();
        let mut reader = scope.open(1 << 20);
        let follower = Follower::new(Arc::clone(&scope), provider(path));
        let start = Instant::now();
        follower.follow(track.clone(), 1.0, true);
        // Until 0.3 s arrived, never more than was heard by then: not the whole song at once.
        // Slow runners take a while to open the track, so only the end of the wait is bounded.
        let mut samples = Vec::new();
        let mut n = 0;
        let seconds = loop {
            samples.clear();
            n += reader.read(&mut samples);
            let elapsed = start.elapsed().as_secs_f64();
            if let Some(spec) = scope.format() {
                let seconds = n as f64 / spec.channels as f64 / f64::from(spec.sample_rate);
                assert!(
                    seconds <= elapsed + TICK.as_secs_f64(),
                    "{seconds} s after {elapsed} s"
                );
                if seconds >= 0.3 {
                    break seconds;
                }
            }
            assert!(elapsed < 10.0, "{n} samples in 10 s");
            std::thread::sleep(Duration::from_millis(10));
        };
        // paused where it got to: nothing more
        follower.follow(track, 1.0 + seconds, false);
        std::thread::sleep(TICK * 3);
        reader.read(&mut Vec::new());
        let (n, _) = heard(&scope, &mut reader, Duration::from_millis(200));
        assert_eq!(n, 0);
    }

    #[test]
    fn a_track_that_cannot_be_opened_feeds_nothing() {
        let scope = Scope::new();
        let mut reader = scope.open(1 << 16);
        let follower = Follower::new(Arc::clone(&scope), provider("/nonexistent.mp3".into()));
        follower.follow(song().0, 0.0, true);
        let (n, _) = heard(&scope, &mut reader, Duration::from_millis(200));
        assert_eq!(n, 0);
    }

    #[test]
    fn the_position_runs_on_while_playing() {
        let at = Instant::now();
        let p = Playing {
            track: Track::default(),
            position: 10.0,
            playing: true,
            at,
        };
        assert!((p.heard(at + Duration::from_millis(1500)) - 11.5).abs() < 1e-9);
        let paused = Playing {
            playing: false,
            ..p
        };
        assert_eq!(paused.heard(at + Duration::from_secs(5)), 10.0);
    }
}

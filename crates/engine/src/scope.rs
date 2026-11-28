// SPDX-License-Identifier: GPL-3.0-only
//! A copy of the audio on its way to the output, for the visualizer and the spectrum.
//!
//! [`ScopedOutputFactory`] wraps any [`OutputFactory`]: every stream it opens hands the samples it plays to a
//! [`Scope`], at the moment the output callback takes them from the ring buffer (before volume and equalizer, so the
//! picture does not follow the volume knob). Each reader (the visualizer, the spectrum behind the equalizer curve)
//! has a ring of its own and takes them with [`ScopeReader::read`]. The callback never waits: without a reader it
//! does nothing, and what does not fit into a reader's ring is dropped.
//!
//! A host whose audio arrives some other way (the web player's visualizer runs in a worker of its own and gets the
//! samples over a message port) feeds a scope of its own with [`Scope::set_format`] and [`Scope::feed`].

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use rtrb::{Consumer, Producer, RingBuffer};

use crate::Error;
use crate::output::{AudioOutput, OutputFactory, OutputShared, OutputSpec};

/// Where the output callback leaves its samples. Shared by the factory, every stream it opened and the reader.
#[derive(Debug, Default)]
pub struct Scope {
    /// The ring of each reader, with that reader's number.
    producers: Mutex<Vec<(u64, Producer<f32>)>>,
    /// Number of the last reader opened.
    readers: AtomicU64,
    /// A reader is attached: the callback copies samples.
    active: AtomicBool,
    /// Format of the stream that feeds the scope (0 = none opened yet).
    sample_rate: AtomicU32,
    channels: AtomicU32,
    /// Samples the readers' rings had no room for.
    dropped: AtomicU64,
}

impl Scope {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Start copying samples into a ring of `capacity` samples for the returned reader, besides the readers already
    /// open.
    pub fn open(self: &Arc<Self>, capacity: usize) -> ScopeReader {
        let (producer, consumer) = RingBuffer::new(capacity.max(1));
        let id = self.readers.fetch_add(1, Ordering::Relaxed) + 1;
        self.producers.lock().push((id, producer));
        self.active.store(true, Ordering::Release);
        ScopeReader {
            consumer,
            scope: Arc::clone(self),
            id,
        }
    }

    /// Format of the stream currently feeding the scope; `None` before an output was opened.
    pub fn format(&self) -> Option<OutputSpec> {
        let sample_rate = self.sample_rate.load(Ordering::Acquire);
        let channels = self.channels.load(Ordering::Acquire) as usize;
        (sample_rate > 0 && channels > 0).then_some(OutputSpec {
            sample_rate,
            channels,
        })
    }

    /// Samples dropped because a reader fell behind.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// The format of the samples [`Self::feed`] gets from now on.
    pub fn set_format(&self, spec: OutputSpec) {
        self.sample_rate.store(spec.sample_rate, Ordering::Release);
        self.channels
            .store(u32::try_from(spec.channels).unwrap_or(0), Ordering::Release);
    }

    /// The output's side: copy `samples` (interleaved, whole frames) to every reader. Never blocks: a busy lock (a
    /// reader is being opened or closed) or a full ring drops them.
    pub fn feed(&self, samples: &[f32]) {
        if !self.active.load(Ordering::Acquire) {
            return;
        }
        let Some(mut producers) = self.producers.try_lock() else {
            return;
        };
        for (_, producer) in producers.iter_mut() {
            let n = producer.slots().min(samples.len());
            if let Ok(mut chunk) = producer.write_chunk(n) {
                let (a, b) = chunk.as_mut_slices();
                let split = a.len();
                a.copy_from_slice(&samples[..split]);
                b.copy_from_slice(&samples[split..n]);
                chunk.commit_all();
            }
            if n < samples.len() {
                self.dropped
                    .fetch_add((samples.len() - n) as u64, Ordering::Relaxed);
            }
        }
    }

    /// Reader `id` is gone: stop copying for it.
    fn close(&self, id: u64) {
        let mut producers = self.producers.lock();
        producers.retain(|(reader, _)| *reader != id);
        self.active.store(!producers.is_empty(), Ordering::Release);
    }
}

/// A reader of a [`Scope`]. Dropping it stops the copying for it.
#[derive(Debug)]
pub struct ScopeReader {
    consumer: Consumer<f32>,
    scope: Arc<Scope>,
    id: u64,
}

impl ScopeReader {
    /// Append every sample that arrived since the last call to `out` (interleaved, in [`Scope::format`]).
    pub fn read(&mut self, out: &mut Vec<f32>) -> usize {
        let n = self.consumer.slots();
        if let Ok(chunk) = self.consumer.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            out.extend_from_slice(a);
            out.extend_from_slice(b);
            chunk.commit_all();
        }
        n
    }

    pub fn format(&self) -> Option<OutputSpec> {
        self.scope.format()
    }
}

impl Drop for ScopeReader {
    fn drop(&mut self) {
        self.scope.close(self.id);
    }
}

/// An [`OutputFactory`] whose streams also feed a [`Scope`].
#[derive(Debug)]
pub struct ScopedOutputFactory<F> {
    inner: F,
    scope: Arc<Scope>,
}

impl<F: OutputFactory> ScopedOutputFactory<F> {
    pub fn new(inner: F, scope: Arc<Scope>) -> Self {
        Self { inner, scope }
    }
}

impl<F: OutputFactory> OutputFactory for ScopedOutputFactory<F> {
    fn open(
        &self,
        shared: Arc<OutputShared>,
        buffer: Duration,
    ) -> Result<(Box<dyn AudioOutput>, Producer<f32>), Error> {
        shared.set_scope(Arc::clone(&self.scope));
        let (output, producer) = self.inner.open(shared, buffer)?;
        self.scope.set_format(output.spec());
        Ok((output, producer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reader_gets_what_was_fed_and_nothing_before_it() {
        let scope = Scope::new();
        scope.feed(&[1.0, 2.0]);
        let mut reader = scope.open(8);
        scope.feed(&[3.0, 4.0, 5.0, 6.0]);
        let mut out = Vec::new();
        assert_eq!(reader.read(&mut out), 4);
        assert_eq!(out, [3.0, 4.0, 5.0, 6.0]);
        assert_eq!(reader.read(&mut out), 0);
    }

    #[test]
    fn a_full_ring_drops_instead_of_waiting() {
        let scope = Scope::new();
        let mut reader = scope.open(4);
        scope.feed(&[1.0; 6]);
        assert_eq!(scope.dropped(), 2);
        let mut out = Vec::new();
        assert_eq!(reader.read(&mut out), 4);
        // wraps around the ring
        scope.feed(&[2.0, 3.0, 4.0]);
        out.clear();
        reader.read(&mut out);
        assert_eq!(out, [2.0, 3.0, 4.0]);
    }

    #[test]
    fn dropping_the_reader_stops_the_copying() {
        let scope = Scope::new();
        let reader = scope.open(4);
        drop(reader);
        scope.feed(&[1.0; 4]);
        assert_eq!(scope.dropped(), 0);
        assert!(scope.producers.lock().is_empty());
    }

    #[test]
    fn every_reader_gets_every_sample_until_it_is_dropped() {
        let scope = Scope::new();
        let mut first = scope.open(8);
        let mut second = scope.open(6);
        scope.feed(&[1.0, 2.0]);
        let mut out = Vec::new();
        assert_eq!(first.read(&mut out), 2);
        out.clear();
        assert_eq!(second.read(&mut out), 2);
        assert_eq!(out, [1.0, 2.0]);
        // A ring that is too small loses samples; the other reader gets them all.
        scope.feed(&[3.0; 8]);
        assert_eq!(first.read(&mut Vec::new()), 8);
        assert_eq!(second.read(&mut Vec::new()), 6);
        assert_eq!(scope.dropped(), 2);
        drop(first);
        scope.feed(&[4.0, 5.0]);
        out.clear();
        assert_eq!(second.read(&mut out), 2);
        assert_eq!(out, [4.0, 5.0]);
        drop(second);
        assert!(scope.producers.lock().is_empty());
    }

    #[test]
    fn the_output_callback_feeds_the_samples_before_volume() {
        let scope = Scope::new();
        let shared = OutputShared::default();
        shared.set_scope(scope.clone());
        shared.set_gain(0.5);
        let mut reader = scope.open(64);
        let (mut producer, mut consumer) = RingBuffer::new(64);
        for s in [0.1f32, 0.2, 0.3, 0.4] {
            producer.push(s).expect("room");
        }
        let mut out = [0.0f32; 4];
        assert_eq!(
            crate::output::render(&mut consumer, &shared, &mut out, 2),
            2
        );
        let mut seen = Vec::new();
        reader.read(&mut seen);
        assert_eq!(seen, [0.1, 0.2, 0.3, 0.4]);
        assert!(
            (out[3] - 0.2).abs() < 1e-6,
            "the output still gets the volume: {out:?}"
        );
    }

    #[test]
    fn the_pull_output_feeds_what_the_host_takes_before_volume() {
        let scope = Scope::new();
        let spec = OutputSpec {
            sample_rate: 44_100,
            channels: 2,
        };
        let (pull, handle) = crate::output::PullOutputFactory::new(spec);
        let factory = ScopedOutputFactory::new(pull, scope.clone());
        let shared = Arc::new(OutputShared::default());
        shared.set_gain(0.5);
        let (_output, mut producer) = factory
            .open(Arc::clone(&shared), Duration::from_millis(100))
            .expect("open");
        assert_eq!(scope.format(), Some(spec));
        let mut reader = scope.open(64);
        for s in [0.1f32, 0.2, 0.3, 0.4, 0.5, 0.6] {
            producer.push(s).expect("room");
        }
        let mut out = [0.0f32; 4];
        assert_eq!(handle.pull(&mut out), 2);
        let mut seen = Vec::new();
        reader.read(&mut seen);
        assert_eq!(seen, [0.1, 0.2, 0.3, 0.4]);
        assert!(
            (out[3] - 0.2).abs() < 1e-6,
            "the host still gets the volume: {out:?}"
        );
    }

    #[test]
    fn a_host_feeds_a_scope_of_its_own() {
        let scope = Scope::new();
        assert_eq!(scope.format(), None);
        let spec = OutputSpec {
            sample_rate: 48_000,
            channels: 2,
        };
        scope.set_format(spec);
        let mut reader = scope.open(8);
        scope.feed(&[0.5, -0.5]);
        let mut out = Vec::new();
        reader.read(&mut out);
        assert_eq!((reader.format(), out), (Some(spec), vec![0.5, -0.5]));
    }

    #[test]
    fn opened_streams_feed_the_scope_and_report_their_format() {
        let scope = Scope::new();
        let spec = OutputSpec {
            sample_rate: 48_000,
            channels: 2,
        };
        let factory = ScopedOutputFactory::new(
            crate::output::NullOutputFactory::new(spec, 1.0),
            scope.clone(),
        );
        let mut reader = scope.open(1 << 16);
        let (_output, mut producer) = factory
            .open(
                Arc::new(OutputShared::default()),
                Duration::from_millis(100),
            )
            .expect("open");
        assert_eq!(scope.format(), Some(spec));
        while producer.push(0.25).is_ok() {}
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut seen = Vec::new();
        while seen.is_empty() && std::time::Instant::now() < deadline {
            reader.read(&mut seen);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!seen.is_empty() && seen.iter().all(|&s| s == 0.25));
    }
}

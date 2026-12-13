// SPDX-License-Identifier: GPL-3.0-only
//! Covers of the local library and of the server, read and made small on worker threads, the latest asked first
//! (the ones on screen), and kept on the UI thread up to a budget of bytes.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

use image::{ImageReader, Limits};
use infrasonic_core::local::LocalLibrary;
use infrasonic_subsonic::Client;
use parking_lot::{Condvar, Mutex, RwLock};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use tokio::sync::mpsc::UnboundedSender;

use crate::desktop::Msg;

/// The bytes of covers kept; the least recently wanted go first.
const BUDGET: usize = 128 << 20;
/// The largest picture decoded, per side.
const MAX_SIDE: u32 = 8192;
const WORKERS: usize = 2;

/// A cover made small, on its way to the UI thread.
pub type Pixels = SharedPixelBuffer<Rgba8Pixel>;

#[derive(Default)]
struct Wanted {
    ids: Vec<String>,
    closed: bool,
}

/// The covers on the UI thread, and the queue of the ones wanted.
pub struct Covers {
    kept: HashMap<String, (Image, usize, u64)>,
    bytes: usize,
    clock: u64,
    asked: HashSet<String>,
    wanted: Arc<(Mutex<Wanted>, Condvar)>,
    server: Arc<RwLock<Option<Client>>>,
}

impl std::fmt::Debug for Covers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Covers")
            .field("kept", &self.kept.len())
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

impl Covers {
    /// Start the workers: they read covers from `library` or the server, `side` pixels at most, and send them as
    /// [`Msg::Cover`]. The server's are asked for on the runtime of the thread that calls this.
    pub fn new(library: Arc<LocalLibrary>, side: u32, to: UnboundedSender<Msg>) -> Self {
        let wanted: Arc<(Mutex<Wanted>, Condvar)> = Arc::default();
        let server: Arc<RwLock<Option<Client>>> = Arc::default();
        let runtime = tokio::runtime::Handle::current();
        for n in 0..WORKERS {
            let wanted = Arc::clone(&wanted);
            let library = Arc::clone(&library);
            let server = Arc::clone(&server);
            let runtime = runtime.clone();
            let to = to.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("covers-{n}"))
                .spawn(move || {
                    while let Some(id) = next(&wanted) {
                        let bytes = if infrasonic_core::is_local_item(&id) {
                            library.cover(&id).ok()
                        } else {
                            let client = server.read().clone();
                            client.and_then(|c| {
                                runtime
                                    .block_on(c.get_cover_art(&id, Some(side)))
                                    .inspect_err(|e| tracing::debug!("no cover {id}: {e}"))
                                    .ok()
                            })
                        };
                        let pixels = bytes.and_then(|bytes| small(&bytes, side));
                        if to.send(Msg::Cover(id, pixels)).is_err() {
                            return;
                        }
                    }
                });
            if let Err(e) = spawned {
                tracing::warn!("no covers: {e}");
            }
        }
        Self {
            kept: HashMap::new(),
            bytes: 0,
            clock: 0,
            asked: HashSet::new(),
            wanted,
            server,
        }
    }

    /// Ask `client` for the covers that are not local from now on, and forget those of the server before.
    pub fn set_server(&mut self, client: Option<Client>) {
        *self.server.write() = client;
        self.kept.retain(|id, _| infrasonic_core::is_local_item(id));
        self.bytes = self.kept.values().map(|(_, bytes, _)| bytes).sum();
        self.asked.clear();
    }

    /// The cover `id`, if it is kept; else it is asked for, and comes as [`Msg::Cover`].
    pub fn get(&mut self, id: &str) -> Option<Image> {
        self.clock += 1;
        if let Some((image, _, used)) = self.kept.get_mut(id) {
            *used = self.clock;
            return Some(image.clone());
        }
        if self.asked.insert(id.to_string()) {
            let (lock, ready) = &*self.wanted;
            lock.lock().ids.push(id.to_string());
            ready.notify_one();
        }
        None
    }

    /// The cover `id`, if it is kept, without asking for it.
    pub fn kept(&self, id: &str) -> Option<Image> {
        self.kept.get(id).map(|(image, _, _)| image.clone())
    }

    /// Forget the local covers, as their files changed.
    pub fn forget_local(&mut self) {
        self.kept
            .retain(|id, _| !infrasonic_core::is_local_item(id));
        self.bytes = self.kept.values().map(|(_, bytes, _)| bytes).sum();
        self.asked.retain(|id| !infrasonic_core::is_local_item(id));
    }

    /// Keep a cover that came; the ids of those that made room for it.
    pub fn keep(&mut self, id: &str, pixels: Option<Pixels>) -> (Option<Image>, Vec<String>) {
        self.asked.remove(id);
        let Some(pixels) = pixels else {
            return (None, Vec::new());
        };
        let size = pixels.as_bytes().len();
        let image = Image::from_rgba8(pixels);
        let mut gone = Vec::new();
        while self.bytes + size > BUDGET {
            let Some(oldest) = self
                .kept
                .iter()
                .min_by_key(|(_, (_, _, used))| *used)
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            if let Some((_, bytes, _)) = self.kept.remove(&oldest) {
                self.bytes -= bytes;
            }
            gone.push(oldest);
        }
        self.clock += 1;
        self.bytes += size;
        self.kept
            .insert(id.to_string(), (image.clone(), size, self.clock));
        (Some(image), gone)
    }
}

impl Drop for Covers {
    fn drop(&mut self) {
        let (lock, ready) = &*self.wanted;
        lock.lock().closed = true;
        ready.notify_all();
    }
}

/// The latest wanted id; `None` once the covers are dropped.
fn next(wanted: &(Mutex<Wanted>, Condvar)) -> Option<String> {
    let (lock, ready) = wanted;
    let mut w = lock.lock();
    loop {
        if w.closed {
            return None;
        }
        if let Some(id) = w.ids.pop() {
            return Some(id);
        }
        ready.wait(&mut w);
    }
}

/// A picture made at most `side` pixels on each side; `None` if it is no picture.
pub fn small(bytes: &[u8], side: u32) -> Option<Pixels> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let picture = reader.decode().ok()?.thumbnail(side, side).into_rgba8();
    Some(SharedPixelBuffer::clone_from_slice(
        picture.as_raw(),
        picture.width(),
        picture.height(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_are_made_small_and_junk_is_none() {
        let cover = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/local/Collection/Ada Sine/Waves (2021)/cover.jpg"
        ))
        .expect("test cover");
        let pixels = small(&cover, 64).expect("a picture");
        assert!(pixels.width() <= 64 && pixels.height() <= 64);
        assert!(pixels.width() == 64 || pixels.height() == 64);
        assert!(small(b"no picture", 64).is_none());
    }
}

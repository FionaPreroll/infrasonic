// SPDX-License-Identifier: GPL-3.0-only
//! Covers of the local library and of the server, read and made small on worker threads, the latest asked first
//! (the ones on screen), and kept on the UI thread up to a budget of bytes. The server's covers are also kept on
//! disk, so that they show again without asking the server, and when it cannot be reached.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use image::{ImageReader, Limits};
use infrasonic_core::Catalogue;
use infrasonic_core::catalogue::Source as Where;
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
/// The bytes of the server's covers kept on disk, per server; the least recently read go first.
const DISK_BUDGET: u64 = 256 << 20;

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
    server: Arc<RwLock<Option<Server>>>,
    /// The local library, which tells its covers from the server's.
    library: Catalogue,
}

/// The server the covers come from, and the folder its covers are kept in.
#[derive(Clone)]
struct Server {
    client: Client,
    dir: Option<PathBuf>,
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
        let server: Arc<RwLock<Option<Server>>> = Arc::default();
        let runtime = tokio::runtime::Handle::current();
        let catalogue = Catalogue::new(None, Some(Arc::clone(&library)));
        for n in 0..WORKERS {
            let wanted = Arc::clone(&wanted);
            let library = Arc::clone(&library);
            let catalogue = catalogue.clone();
            let server = Arc::clone(&server);
            let runtime = runtime.clone();
            let to = to.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("covers-{n}"))
                .spawn(move || {
                    while let Some(id) = next(&wanted) {
                        let bytes = if catalogue.source(&id) == Where::Library {
                            library.cover(&id).ok()
                        } else {
                            let server = server.read().clone();
                            server.and_then(|s| {
                                let file = s.dir.as_deref().map(|d| d.join(file_name(&id, side)));
                                file.as_deref().and_then(read_kept).or_else(|| {
                                    let bytes = runtime
                                        .block_on(s.client.get_cover_art(&id, Some(side)))
                                        .inspect_err(|e| tracing::debug!("no cover {id}: {e}"))
                                        .ok()?;
                                    if let Some(file) = &file {
                                        write_kept(file, &bytes);
                                    }
                                    Some(bytes)
                                })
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
            library: catalogue,
        }
    }

    /// Ask `client` for the covers that are not local from now on, keeping them in `dir`, and forget those of the
    /// server before.
    pub fn set_server(&mut self, client: Option<Client>, dir: Option<PathBuf>) {
        if let Some(dir) = dir.clone() {
            let pruned = std::thread::Builder::new()
                .name("covers-prune".into())
                .spawn(move || prune(&dir, DISK_BUDGET));
            if let Err(e) = pruned {
                tracing::warn!("covers kept on disk are not pruned: {e}");
            }
        }
        *self.server.write() = client.map(|client| Server { client, dir });
        let library = self.library.clone();
        self.kept
            .retain(|id, _| library.source(id) == Where::Library);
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
        let library = self.library.clone();
        self.kept
            .retain(|id, _| library.source(id) != Where::Library);
        self.bytes = self.kept.values().map(|(_, bytes, _)| bytes).sum();
        self.asked.retain(|id| library.source(id) != Where::Library);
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

/// The file of the cover `id`, `side` pixels large: the id with every byte other than a letter, a digit or `-`
/// written as `_` and two hex digits, so that two ids never share a file.
fn file_name(id: &str, side: u32) -> String {
    let mut name = String::with_capacity(id.len() + 8);
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' {
            name.push(char::from(b));
        } else {
            name.push_str(&format!("_{b:02x}"));
        }
    }
    format!("{name}.{side}")
}

/// A cover kept on disk; reading it makes it the last one pruned.
fn read_kept(file: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(file).ok()?;
    if let Ok(f) = std::fs::File::options().write(true).open(file) {
        let _ = f.set_modified(SystemTime::now());
    }
    Some(bytes)
}

/// Keep a cover on disk; written aside first, so that a cover is never read half written.
fn write_kept(file: &Path, bytes: &[u8]) {
    let Some(dir) = file.parent() else { return };
    let aside = file.with_extension("part");
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&aside, bytes))
        .and_then(|()| std::fs::rename(&aside, file));
    if let Err(e) = written {
        tracing::debug!("cover not kept on disk: {e}");
    }
}

/// Delete the covers in `dir` read longest ago until they take `budget` bytes at most.
fn prune(dir: &Path, budget: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            meta.is_file().then(|| {
                (
                    meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    meta.len(),
                    e.path(),
                )
            })
        })
        .collect();
    let mut bytes: u64 = files.iter().map(|(_, len, _)| len).sum();
    files.sort();
    for (_, len, path) in files {
        if bytes <= budget {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            bytes -= len;
        }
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

    #[test]
    fn covers_on_disk_have_one_file_each_and_the_oldest_go_first() {
        assert_eq!(file_name("al-12ab", 300), "al-12ab.300");
        assert_eq!(file_name("a/b", 300), "a_2fb.300");
        assert_ne!(file_name("a/b", 300), file_name("a_2fb", 300));
        assert_ne!(file_name("a.b", 300), file_name("a", 300));

        let dir = tempfile::tempdir().expect("temp dir");
        let old = dir.path().join(file_name("old", 300));
        write_kept(&old, &[0; 100]);
        let f = std::fs::File::options()
            .write(true)
            .open(&old)
            .expect("old");
        f.set_modified(SystemTime::UNIX_EPOCH)
            .expect("set modified");
        write_kept(&dir.path().join(file_name("new", 300)), &[0; 100]);
        assert_eq!(read_kept(&old).map(|b| b.len()), Some(100));
        // Read just now, the old cover is the newest; the other goes.
        prune(dir.path(), 150);
        assert!(old.exists());
        assert!(!dir.path().join(file_name("new", 300)).exists());
        prune(dir.path(), 0);
        assert!(!old.exists());
    }
}

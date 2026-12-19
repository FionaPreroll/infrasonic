// SPDX-License-Identifier: GPL-3.0-only
//! Progressive byte sources.
//!
//! A [`StreamWriter`] is fed by whoever downloads the audio (core uses an async HTTP client),
//! the matching [`StreamReader`] implements `Read + Seek` for the decoder and blocks until the
//! requested bytes have arrived. This keeps the engine independent of any HTTP stack or async
//! runtime. The bytes are held in memory ([`stream_pair`]) or, where the song is being written
//! into a cache anyway, in that file ([`file_pair`]). Internet radio has no end: a [`LiveWriter`]
//! and [`LiveReader`] keep only what is not read yet.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write as _};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::{Condvar, Mutex};
use symphonia::core::io::MediaSource;

/// How long a read waits for new data before giving up.
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
/// The most of a song kept in memory: a stream that goes on beyond it (a broken transcoder, a
/// hostile server) fails instead of filling the memory. Far above an album as one FLAC file;
/// lower where the address space is 32 bits (older phones, WebAssembly).
pub const MAX_STREAM_BYTES: u64 = if cfg!(target_pointer_width = "64") {
    2 << 30
} else {
    512 << 20
};

#[derive(Debug, Default)]
struct State {
    /// Bytes arrived.
    len: u64,
    /// The first bytes, this many, are in the file; the reader reads them from there.
    in_file: u64,
    /// The bytes after those in the file.
    data: Vec<u8>,
    total: Option<u64>,
    done: bool,
    error: Option<String>,
    cancelled: bool,
}

#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    cond: Condvar,
    /// The most bytes the stream takes.
    limit: u64,
}

/// Create a connected writer/reader pair. `expected_len` is the `Content-Length`, if known.
/// The stream takes at most [`MAX_STREAM_BYTES`].
pub fn stream_pair(expected_len: Option<u64>) -> (StreamWriter, StreamReader) {
    pair(expected_len, MAX_STREAM_BYTES, None)
}

/// Like [`stream_pair`], but the bytes go into `file`, an empty file open for writing, and the
/// reader reads them back through `reader`, a second handle of the same file: a long song does
/// not fill the memory. If writing fails (a full disk), the rest of the song is held in memory;
/// the file then stays short of the song.
pub fn file_pair(
    file: File,
    reader: File,
    expected_len: Option<u64>,
) -> (StreamWriter, StreamReader) {
    pair(expected_len, MAX_STREAM_BYTES, Some((file, reader)))
}

fn pair(
    expected_len: Option<u64>,
    limit: u64,
    files: Option<(File, File)>,
) -> (StreamWriter, StreamReader) {
    let shared = Arc::new(Shared {
        limit,
        ..Shared::default()
    });
    let (file, reader) = files.unzip();
    {
        let mut st = shared.state.lock();
        st.total = expected_len;
        if file.is_none()
            && let Some(n) = expected_len.and_then(|n| usize::try_from(n).ok())
        {
            st.data.reserve(n.min(256 * 1024 * 1024));
        }
    }
    (
        StreamWriter {
            shared: shared.clone(),
            finished: false,
            file,
        },
        StreamReader {
            shared,
            pos: 0,
            timeout: STALL_TIMEOUT,
            file: reader,
        },
    )
}

/// Producer side of a progressive source.
#[derive(Debug)]
pub struct StreamWriter {
    shared: Arc<Shared>,
    finished: bool,
    /// Where the bytes go while writing works; see [`file_pair`].
    file: Option<File>,
}

impl StreamWriter {
    /// Append bytes. Returns `false` if the download can stop: the reader is gone, or the
    /// stream outgrew its limit (then it fails once the reader gets to that point).
    pub fn push(&self, bytes: &[u8]) -> bool {
        let mut st = self.shared.state.lock();
        if st.cancelled || st.done {
            return false;
        }
        if st.len + bytes.len() as u64 > self.shared.limit {
            st.done = true;
            st.error = Some(format!(
                "the song is larger than {} MB",
                self.shared.limit >> 20
            ));
            drop(st);
            self.shared.cond.notify_all();
            return false;
        }
        if let Some(mut file) = self.file.as_ref()
            && st.in_file == st.len
        {
            // Written before the reader hears of it, without holding up the reader meanwhile.
            drop(st);
            let written = file.write_all(bytes);
            st = self.shared.state.lock();
            match written {
                Ok(()) => st.in_file += bytes.len() as u64,
                Err(e) => tracing::warn!("the song goes on in memory: {e}"),
            }
        }
        if st.in_file < st.len + bytes.len() as u64 {
            st.data.extend_from_slice(bytes);
        }
        st.len += bytes.len() as u64;
        drop(st);
        self.shared.cond.notify_all();
        true
    }

    /// Set the total length once it is known (e.g. from `Content-Length`).
    pub fn set_len(&self, len: u64) {
        self.shared.state.lock().total = Some(len);
        self.shared.cond.notify_all();
    }

    /// Whether the reader side has been dropped.
    pub fn is_cancelled(&self) -> bool {
        self.shared.state.lock().cancelled
    }

    /// Number of bytes received so far.
    pub fn len(&self) -> usize {
        usize::try_from(self.shared.state.lock().len).unwrap_or(usize::MAX)
    }

    /// Whether no bytes have been received yet.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Mark the stream as complete.
    pub fn finish(mut self) {
        self.close(None);
    }

    /// Mark the stream as failed; readers get an I/O error once they reach the end of data.
    pub fn fail(mut self, message: impl Into<String>) {
        self.close(Some(message.into()));
    }

    fn close(&mut self, error: Option<String>) {
        if self.finished {
            return;
        }
        self.finished = true;
        let mut st = self.shared.state.lock();
        if st.done {
            // It already failed for its size; that is the reason the reader hears.
            return;
        }
        st.done = true;
        if error.is_none() {
            st.total = Some(st.len);
        }
        st.error = error;
        drop(st);
        self.shared.cond.notify_all();
    }
}

impl Drop for StreamWriter {
    fn drop(&mut self) {
        self.close(Some("download aborted".into()));
    }
}

/// Consumer side of a progressive source. Implements [`MediaSource`] for Symphonia.
#[derive(Debug)]
pub struct StreamReader {
    shared: Arc<Shared>,
    pos: u64,
    timeout: Duration,
    /// Where the first bytes are read from; see [`file_pair`].
    file: Option<File>,
}

impl StreamReader {
    /// A reader over bytes that are already complete (files, caches, tests).
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        let (w, r) = stream_pair(Some(bytes.len() as u64));
        w.push(&bytes);
        w.finish();
        r
    }

    /// Change how long reads wait for missing data.
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// Bytes received so far.
    pub fn available(&self) -> u64 {
        self.shared.state.lock().len
    }

    /// Whether the download completed successfully.
    pub fn is_complete(&self) -> bool {
        let st = self.shared.state.lock();
        st.done && st.error.is_none()
    }
}

impl Drop for StreamReader {
    fn drop(&mut self) {
        self.shared.state.lock().cancelled = true;
        self.shared.cond.notify_all();
    }
}

impl Read for StreamReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut st = self.shared.state.lock();
        loop {
            if self.pos < st.in_file {
                let n = (st.in_file - self.pos).min(buf.len() as u64) as usize;
                drop(st);
                return self.read_file(&mut buf[..n]);
            }
            if self.pos < st.len {
                let start = usize::try_from(self.pos - st.in_file).map_err(io::Error::other)?;
                let n = buf.len().min(st.data.len() - start);
                buf[..n].copy_from_slice(&st.data[start..start + n]);
                self.pos += n as u64;
                return Ok(n);
            }
            if st.done {
                return match &st.error {
                    Some(e) => Err(io::Error::new(io::ErrorKind::UnexpectedEof, e.clone())),
                    None => Ok(0),
                };
            }
            if self.shared.cond.wait_for(&mut st, self.timeout).timed_out()
                && st.len <= self.pos
                && !st.done
            {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "stream stalled: no data received",
                ));
            }
        }
    }
}

impl StreamReader {
    /// Bytes at the position from the file, which holds them already.
    fn read_file(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let file = self
            .file
            .as_mut()
            .ok_or_else(|| io::Error::other("no file"))?;
        file.seek(SeekFrom::Start(self.pos))?;
        let n = file.read(buf)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the file is shorter than what was written",
            ));
        }
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let new = match pos {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
            SeekFrom::End(d) => {
                let mut st = self.shared.state.lock();
                while st.total.is_none() && !st.done {
                    if self.shared.cond.wait_for(&mut st, self.timeout).timed_out() {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "stream length unknown",
                        ));
                    }
                }
                let total = st.total.unwrap_or(st.len);
                total.checked_add_signed(d)
            }
        };
        match new {
            Some(p) => {
                self.pos = p;
                Ok(p)
            }
            None => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek before start of stream",
            )),
        }
    }
}

impl MediaSource for StreamReader {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        self.shared.state.lock().total
    }
}

/// The most bytes of a live stream that wait unread; the writer waits while there are as many.
pub const LIVE_BYTES: usize = 1 << 20;

#[derive(Debug, Default)]
struct LiveState {
    data: VecDeque<u8>,
    /// Bytes read so far.
    read: u64,
    done: bool,
    error: Option<String>,
    cancelled: bool,
}

#[derive(Debug, Default)]
struct LiveShared {
    state: Mutex<LiveState>,
    cond: Condvar,
}

/// A connected pair for a stream without end or length (internet radio): what was read is
/// forgotten, and there is no seeking.
pub fn live_pair() -> (LiveWriter, LiveReader) {
    let shared = Arc::new(LiveShared::default());
    (
        LiveWriter {
            shared: Arc::clone(&shared),
        },
        LiveReader {
            shared,
            timeout: STALL_TIMEOUT,
        },
    )
}

/// Producer side of a live stream. Dropping it ends the stream.
#[derive(Debug)]
pub struct LiveWriter {
    shared: Arc<LiveShared>,
}

impl LiveWriter {
    /// Append bytes. Returns `false` if the reader is gone.
    pub fn push(&self, bytes: &[u8]) -> bool {
        let mut st = self.shared.state.lock();
        if st.cancelled {
            return false;
        }
        st.data.extend(bytes);
        drop(st);
        self.shared.cond.notify_all();
        true
    }

    /// Whether [`LIVE_BYTES`] wait unread: then the writer waits before it pushes more.
    pub fn is_full(&self) -> bool {
        self.shared.state.lock().data.len() >= LIVE_BYTES
    }

    /// The stream broke; the reader hears it once it has read what came before.
    pub fn fail(self, message: impl Into<String>) {
        self.shared.state.lock().error = Some(message.into());
    }
}

impl Drop for LiveWriter {
    fn drop(&mut self) {
        self.shared.state.lock().done = true;
        self.shared.cond.notify_all();
    }
}

/// Consumer side of a live stream. Implements [`MediaSource`] for Symphonia, without seeking.
#[derive(Debug)]
pub struct LiveReader {
    shared: Arc<LiveShared>,
    timeout: Duration,
}

impl Drop for LiveReader {
    fn drop(&mut self) {
        let mut st = self.shared.state.lock();
        st.cancelled = true;
        st.data.clear();
    }
}

impl Read for LiveReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut st = self.shared.state.lock();
        loop {
            if !st.data.is_empty() {
                let n = st.data.read(buf)?;
                st.read += n as u64;
                return Ok(n);
            }
            if st.done {
                return match &st.error {
                    Some(e) => Err(io::Error::new(io::ErrorKind::UnexpectedEof, e.clone())),
                    None => Ok(0),
                };
            }
            if self.shared.cond.wait_for(&mut st, self.timeout).timed_out()
                && st.data.is_empty()
                && !st.done
            {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "stream stalled: no data received",
                ));
            }
        }
    }
}

impl Seek for LiveReader {
    /// Only where it is: a live stream cannot seek.
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let read = self.shared.state.lock().read;
        match pos {
            SeekFrom::Current(0) => Ok(read),
            SeekFrom::Start(p) if p == read => Ok(read),
            _ => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "a live stream cannot seek",
            )),
        }
    }
}

impl MediaSource for LiveReader {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_complete_buffer() {
        let mut r = StreamReader::from_bytes(b"hello world".to_vec());
        let mut s = String::new();
        r.read_to_string(&mut s).expect("read");
        assert_eq!(s, "hello world");
        assert_eq!(r.byte_len(), Some(11));
    }

    #[test]
    fn reader_waits_for_writer() {
        let (w, mut r) = stream_pair(None);
        let t = std::thread::spawn(move || {
            for chunk in [b"ab".as_slice(), b"cd", b"ef"] {
                std::thread::sleep(Duration::from_millis(10));
                assert!(w.push(chunk));
            }
            w.finish();
        });
        let mut out = Vec::new();
        r.read_to_end(&mut out).expect("read");
        assert_eq!(out, b"abcdef");
        t.join().expect("join");
    }

    #[test]
    fn seek_end_waits_for_length() {
        let (w, mut r) = stream_pair(None);
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            w.push(b"0123456789");
            w.finish();
        });
        assert_eq!(r.seek(SeekFrom::End(-2)).expect("seek"), 8);
        let mut b = [0u8; 2];
        r.read_exact(&mut b).expect("read");
        assert_eq!(&b, b"89");
        t.join().expect("join");
    }

    #[test]
    fn failure_is_reported_after_data() {
        let (w, mut r) = stream_pair(None);
        w.push(b"abc");
        w.fail("boom");
        let mut b = [0u8; 3];
        r.read_exact(&mut b).expect("data first");
        let err = r.read(&mut b).expect_err("then error");
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn too_large_a_stream_fails_after_its_limit() {
        let (w, mut r) = pair(None, 4, None);
        assert!(w.push(b"abc"));
        assert!(!w.push(b"de"), "beyond the limit the download stops");
        assert!(!w.push(b"f"));
        drop(w);
        let mut b = [0u8; 3];
        r.read_exact(&mut b).expect("what fit");
        let err = r.read(&mut b).expect_err("then the reason");
        assert!(err.to_string().contains("larger than"), "{err}");
    }

    #[test]
    fn dropping_reader_cancels_writer() {
        let (w, r) = stream_pair(None);
        drop(r);
        assert!(!w.push(b"x"));
        assert!(w.is_cancelled());
    }

    #[test]
    fn stalled_stream_times_out() {
        let (_w, mut r) = stream_pair(None);
        r.set_timeout(Duration::from_millis(20));
        let mut b = [0u8; 1];
        assert_eq!(
            r.read(&mut b).expect_err("timeout").kind(),
            io::ErrorKind::TimedOut
        );
    }

    #[test]
    fn seek_before_start_is_error() {
        let mut r = StreamReader::from_bytes(vec![1, 2, 3]);
        assert!(r.seek(SeekFrom::Current(-1)).is_err());
    }

    /// A file pair over a new file in `dir`; `writable` false gives the writer a handle that
    /// cannot write, as with a full disk.
    fn files(dir: &tempfile::TempDir, writable: bool) -> (StreamWriter, StreamReader) {
        let path = dir.path().join("song.part");
        let file = File::create(&path).expect("create");
        let file = if writable {
            file
        } else {
            File::open(&path).expect("open")
        };
        file_pair(file, File::open(&path).expect("reopen"), None)
    }

    #[test]
    fn a_file_pair_reads_from_the_file_and_keeps_nothing_in_memory() {
        let dir = tempfile::tempdir().expect("dir");
        let (w, mut r) = files(&dir, true);
        let body: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let sent = body.clone();
        let t = std::thread::spawn(move || {
            for chunk in sent.chunks(7_000) {
                std::thread::sleep(Duration::from_millis(1));
                assert!(w.push(chunk));
            }
            w.finish();
        });
        let mut got = Vec::new();
        r.read_to_end(&mut got).expect("read");
        t.join().expect("join");
        assert!(got == body, "{} bytes, not the same", got.len());
        assert!(r.shared.state.lock().data.is_empty(), "nothing in memory");
        assert_eq!(r.byte_len(), Some(100_000));
        assert_eq!(
            std::fs::read(dir.path().join("song.part")).expect("file"),
            body
        );
        // Back and forth, as a decoder seeks.
        r.seek(SeekFrom::Start(500)).expect("seek");
        let mut b = [0u8; 3];
        r.read_exact(&mut b).expect("read");
        assert_eq!(b, [body[500], body[501], body[502]]);
        r.seek(SeekFrom::End(-1)).expect("seek");
        r.read_exact(&mut b[..1]).expect("read");
        assert_eq!(b[0], body[99_999]);
    }

    #[test]
    fn a_file_that_cannot_be_written_leaves_the_rest_in_memory() {
        let dir = tempfile::tempdir().expect("dir");
        let (w, mut r) = files(&dir, false);
        assert!(w.push(b"abc"));
        assert!(w.push(b"def"));
        w.finish();
        let mut got = Vec::new();
        r.read_to_end(&mut got).expect("read");
        assert_eq!(got, b"abcdef");
        assert!(
            std::fs::read(dir.path().join("song.part"))
                .expect("file")
                .is_empty(),
            "the file stays short of the song"
        );
    }

    #[test]
    fn a_song_whose_file_fails_midway_reads_across_file_and_memory() {
        let dir = tempfile::tempdir().expect("dir");
        let (mut w, mut r) = files(&dir, true);
        let body: Vec<u8> = (0..30_000u32).map(|i| (i % 251) as u8).collect();
        assert!(w.push(&body[..10_000]));
        // The disk is full from here on.
        w.file = Some(File::open(dir.path().join("song.part")).expect("open"));
        assert!(w.push(&body[10_000..20_000]));
        assert!(w.push(&body[20_000..]));
        w.finish();
        let mut got = Vec::new();
        r.read_to_end(&mut got).expect("read");
        assert!(got == body, "{} bytes, not the same", got.len());
        assert_eq!(r.shared.state.lock().in_file, 10_000);
        for at in [9_998, 0, 25_000, 10_000] {
            r.seek(SeekFrom::Start(at)).expect("seek");
            let mut b = [0u8; 4];
            r.read_exact(&mut b).expect("read across");
            assert_eq!(b[..], body[at as usize..at as usize + 4]);
        }
        assert_eq!(
            std::fs::read(dir.path().join("song.part"))
                .expect("file")
                .len(),
            10_000,
            "the file stays short of the song"
        );
    }

    #[test]
    fn a_file_pair_stops_at_its_limit() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("song.part");
        let file = File::create(&path).expect("create");
        let reader = File::open(&path).expect("open");
        let (w, mut r) = pair(None, 4, Some((file, reader)));
        assert!(w.push(b"abc"));
        assert!(!w.push(b"de"));
        drop(w);
        let mut b = [0u8; 3];
        r.read_exact(&mut b).expect("what fit");
        let err = r.read(&mut b).expect_err("then the reason");
        assert!(err.to_string().contains("larger than"), "{err}");
        assert_eq!(std::fs::read(&path).expect("file"), b"abc");
    }

    #[test]
    fn a_live_stream_forgets_what_was_read_and_cannot_seek() {
        let (w, mut r) = live_pair();
        assert!(w.push(b"abcdef"));
        let mut buf = [0; 4];
        assert_eq!(r.read(&mut buf).unwrap(), 4);
        assert_eq!(&buf, b"abcd");
        assert_eq!(r.stream_position().unwrap(), 4);
        assert!(r.seek(SeekFrom::Start(0)).is_err());
        assert!(!r.is_seekable() && r.byte_len().is_none());
        assert!(!w.is_full());
        assert!(w.push(&vec![0; LIVE_BYTES]));
        assert!(w.is_full());
        let mut rest = Vec::new();
        drop(w);
        r.read_to_end(&mut rest).unwrap();
        assert_eq!(rest.len(), 2 + LIVE_BYTES);
    }

    #[test]
    fn a_live_stream_ends_with_its_failure_and_stops_its_writer() {
        let (w, mut r) = live_pair();
        w.push(b"ab");
        w.fail("gone");
        let mut buf = [0; 4];
        assert_eq!(r.read(&mut buf).unwrap(), 2);
        assert_eq!(
            r.read(&mut buf).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        let (w, r) = live_pair();
        drop(r);
        assert!(!w.push(b"ab"));
    }
}

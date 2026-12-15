// SPDX-License-Identifier: GPL-3.0-only
//! One player per configuration file. A second start hands the files and folders it was given to the player that
//! runs already and ends: Explorer's "Open with" starts the player once for each file, and a file manager on Linux
//! starts it again while it runs. macOS hands its files to the running app itself (`macos.rs`).
//!
//! The first player holds a lock on a file, which the system lets go of when it ends, and listens on a local
//! socket beside it. Both are in the user's own folder, where no other user can reach them.

use std::fs::{File, TryLockError};
use std::io::{Read, Write};
use std::net::Shutdown;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

/// The most a second start may send: the paths it was given, as JSON.
const MAX_MESSAGE: u64 = 1 << 20;
/// How long a second start tries to reach the first, which may still be starting.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long either side waits for the other once connected.
const TIMEOUT: Duration = Duration::from_secs(2);

/// What this start of the player is.
#[derive(Debug)]
pub enum Instance {
    /// The first: it runs, and hears of later starts through [`First::listen`].
    First(First),
    /// A later one: the first took its paths.
    Handed,
}

/// The first player, for as long as it runs.
#[derive(Debug)]
pub struct First {
    /// Held until the player ends.
    _lock: Option<File>,
    listener: Option<UnixListener>,
    socket: PathBuf,
}

impl First {
    fn alone() -> Self {
        Self {
            _lock: None,
            listener: None,
            socket: PathBuf::new(),
        }
    }

    /// Hand the paths each later start sends to `open`, on a thread of its own.
    pub fn listen(&mut self, open: impl Fn(Vec<PathBuf>) + Send + 'static) {
        let Some(listener) = self.listener.take() else {
            return;
        };
        let spawned = std::thread::Builder::new()
            .name("instance".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    match stream.and_then(receive) {
                        Ok(paths) => open(paths),
                        Err(e) => tracing::info!("a second start sent nothing: {e}"),
                    }
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("later starts open a window of their own: {e}");
        }
    }
}

impl Drop for First {
    fn drop(&mut self) {
        if !self.socket.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.socket);
        }
    }
}

/// Find out whether a player with the configuration file `config` runs already, keeping the lock and the socket in
/// `dir`; if one does, hand it `paths` (absolute). Where that cannot be told, this player runs on its own, as it
/// did before.
pub fn claim(dir: &Path, config: &Path, paths: &[PathBuf]) -> Instance {
    let key = key(config);
    let socket = dir.join(format!("desktop-{key}.sock"));
    let lock = std::fs::create_dir_all(dir).and_then(|()| {
        File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(dir.join(format!("desktop-{key}.lock")))
    });
    let lock = match lock {
        Ok(lock) => lock,
        Err(e) => {
            tracing::warn!("cannot tell whether the player runs already: {e}");
            return Instance::First(First::alone());
        }
    };
    match lock.try_lock() {
        Ok(()) => {
            // A socket left by a player that ended without removing it.
            let _ = std::fs::remove_file(&socket);
            let listener = UnixListener::bind(&socket)
                .inspect_err(|e| tracing::warn!("later starts open a window of their own: {e}"))
                .ok();
            Instance::First(First {
                _lock: Some(lock),
                listener,
                socket,
            })
        }
        Err(TryLockError::WouldBlock) => match hand(&socket, paths) {
            Ok(()) => Instance::Handed,
            Err(e) => {
                tracing::warn!("the player running does not answer: {e}");
                Instance::First(First::alone())
            }
        },
        Err(TryLockError::Error(e)) => {
            tracing::warn!("cannot tell whether the player runs already: {e}");
            Instance::First(First::alone())
        }
    }
}

/// A short name for the configuration file: players with different ones run side by side.
fn key(config: &Path) -> String {
    use sha2::Digest as _;
    let config = std::path::absolute(config).unwrap_or_else(|_| config.to_path_buf());
    let hash = sha2::Sha256::digest(config.as_os_str().as_encoded_bytes());
    hash[..6].iter().map(|b| format!("{b:02x}")).collect()
}

/// Send `paths` to the first player, which may still be starting, and wait until it has them.
fn hand(socket: &Path, paths: &[PathBuf]) -> std::io::Result<()> {
    // Paths travel as JSON text; the rare one that is no Unicode stays behind.
    let paths: Vec<&PathBuf> = paths
        .iter()
        .filter(|p| {
            let text = p.to_str().is_some();
            if !text {
                tracing::warn!("cannot hand {} to the player running", p.display());
            }
            text
        })
        .collect();
    let message = serde_json::to_vec(&paths).map_err(std::io::Error::other)?;
    let deadline = Instant::now() + PATIENCE;
    let mut stream = loop {
        match UnixStream::connect(socket) {
            Ok(stream) => break stream,
            Err(e) if Instant::now() >= deadline => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.write_all(&message)?;
    stream.shutdown(Shutdown::Write)?;
    let mut answer = [0; 2];
    stream.read_exact(&mut answer)?;
    if &answer == b"ok" {
        Ok(())
    } else {
        Err(std::io::Error::other("an unexpected answer"))
    }
}

/// The paths a later start sent: absolute ones only.
fn receive(mut stream: UnixStream) -> std::io::Result<Vec<PathBuf>> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let mut message = Vec::new();
    (&mut stream).take(MAX_MESSAGE).read_to_end(&mut message)?;
    let paths: Vec<PathBuf> = serde_json::from_slice(&message).map_err(std::io::Error::other)?;
    stream.write_all(b"ok")?;
    Ok(paths.into_iter().filter(|p| p.is_absolute()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_start_hands_its_paths_to_the_first() {
        let dir = tempfile::tempdir().expect("temp dir");
        let config = dir.path().join("config.toml");
        let Instance::First(mut first) = claim(dir.path(), &config, &[]) else {
            panic!("the first start runs");
        };
        let (to, from) = std::sync::mpsc::channel();
        first.listen(move |paths| {
            let _ = to.send(paths);
        });

        let song = dir.path().join("Ada Sine – Morning Tone.mp3");
        assert!(matches!(
            claim(dir.path(), &config, std::slice::from_ref(&song)),
            Instance::Handed
        ));
        assert_eq!(from.recv_timeout(TIMEOUT), Ok(vec![song]));

        // Another configuration is another player.
        let other = claim(dir.path(), &dir.path().join("other.toml"), &[]);
        assert!(matches!(other, Instance::First(_)));
        drop(other);

        // Once the first ends, the next start is the first again.
        drop(first);
        assert!(matches!(
            claim(dir.path(), &config, &[]),
            Instance::First(First { _lock: Some(_), .. })
        ));
    }

    #[test]
    fn relative_paths_and_garbage_are_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        let config = dir.path().join("config.toml");
        let Instance::First(mut first) = claim(dir.path(), &config, &[]) else {
            panic!("the first start runs");
        };
        let (to, from) = std::sync::mpsc::channel();
        first.listen(move |paths| {
            let _ = to.send(paths);
        });
        let socket = first.socket.clone();
        let mut stream = UnixStream::connect(&socket).expect("connect");
        stream.write_all(b"not json").expect("write");
        stream.shutdown(Shutdown::Write).expect("shutdown");
        let song = dir.path().join("b.mp3");
        let message = serde_json::to_vec(&[Path::new("relative.mp3"), &song]).expect("JSON");
        let mut stream = UnixStream::connect(&socket).expect("connect");
        stream.write_all(&message).expect("write");
        stream.shutdown(Shutdown::Write).expect("shutdown");
        let paths = from.recv_timeout(TIMEOUT).expect("paths");
        assert_eq!(paths, vec![song]);
    }
}

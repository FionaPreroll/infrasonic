// SPDX-License-Identifier: GPL-3.0-only
//! The system's media controls: MPRIS on Linux, Now Playing on macOS, the media overlay (SMTC) on Windows. The
//! media keys, the headset's buttons and the system's player widgets reach the player through them, and they show
//! the song playing with its cover.

use std::ffi::c_void;
use std::path::PathBuf;
use std::time::Duration;

use infrasonic_core::engine::{Command, PlayState, Snapshot};
use slint::Image;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use tokio::sync::mpsc::UnboundedSender;

use crate::desktop::Msg;

/// What the system asks of the player.
#[derive(Debug, Clone, PartialEq)]
pub enum MediaAction {
    Command(Command),
    Quit,
}

/// The connection to the system's media controls.
pub struct Media {
    controls: MediaControls,
    /// Where the cover of the song playing is written for the system, which takes covers as files.
    dir: PathBuf,
    /// The song shown, whether with its cover, and the state and position (in steps of five seconds) shown.
    song: Option<(String, bool)>,
    cover: Option<PathBuf>,
    covers: u64,
    state: Option<(PlayState, u64)>,
}

impl std::fmt::Debug for Media {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Media")
            .field("song", &self.song)
            .finish_non_exhaustive()
    }
}

impl Media {
    /// Register with the system, for the window `hwnd` on Windows. Covers go into `dir`.
    pub fn new(
        to: UnboundedSender<Msg>,
        hwnd: Option<*mut c_void>,
        dir: PathBuf,
    ) -> Result<Self, String> {
        #[cfg(all(unix, not(target_os = "macos")))]
        if !session_bus() {
            return Err("no D-Bus session bus".into());
        }
        let mut controls = MediaControls::new(PlatformConfig {
            display_name: "infrasonic",
            dbus_name: "infrasonic",
            hwnd,
        })
        .map_err(|e| format!("{e:?}"))?;
        controls
            .attach(move |e| {
                // In the log, to tell a key the system no longer passes on from one the player misses.
                tracing::info!("the system's media controls ask: {e:?}");
                if let Some(a) = action(e) {
                    let _ = to.send(Msg::Media(a));
                }
            })
            .map_err(|e| format!("{e:?}"))?;
        Ok(Self {
            controls,
            dir,
            song: None,
            cover: None,
            covers: 0,
            state: None,
        })
    }

    /// Show what the engine plays: a new song, or the cover it got, and every few seconds the position.
    pub fn follow(&mut self, s: &Snapshot, cover: Option<&Image>) {
        let id = s.current.as_ref().map(|e| e.track.id.clone());
        let song = id.map(|id| (id, cover.is_some_and(|c| c.size().width > 0)));
        if song != self.song {
            self.song = song;
            self.cover = cover
                .filter(|_| self.song.as_ref().is_some_and(|(_, with)| *with))
                .and_then(|c| self.write(c));
            let url = self
                .cover
                .as_ref()
                .map(|p| format!("file://{}", p.display()));
            let meta = match &s.current {
                Some(e) => MediaMetadata {
                    title: Some(&e.track.title),
                    album: Some(&e.track.album),
                    artist: Some(&e.track.artist),
                    cover_url: url.as_deref(),
                    duration: e.track.duration.map(Duration::from_secs_f64),
                },
                None => MediaMetadata::default(),
            };
            let _ = self.controls.set_metadata(meta);
            self.state = None;
        }
        let state = (s.state, (s.position / 5.0) as u64);
        if self.state != Some(state) {
            self.state = Some(state);
            let progress = Some(MediaPosition(Duration::from_secs_f64(s.position.max(0.0))));
            let _ = self.controls.set_playback(match s.state {
                PlayState::Playing | PlayState::Buffering => MediaPlayback::Playing { progress },
                PlayState::Paused => MediaPlayback::Paused { progress },
                PlayState::Stopped => MediaPlayback::Stopped,
            });
        }
    }

    /// Write the cover as a PNG of its own name, as the system keeps a picture by its address.
    fn write(&mut self, cover: &Image) -> Option<PathBuf> {
        let pixels = cover.to_rgba8()?;
        let picture = image::RgbaImage::from_raw(
            pixels.width(),
            pixels.height(),
            pixels.as_bytes().to_vec(),
        )?;
        if let Some(old) = self.cover.take() {
            let _ = std::fs::remove_file(old);
        }
        self.covers += 1;
        let path = self.dir.join(format!("now-playing-{}.png", self.covers));
        picture
            .save(&path)
            .inspect_err(|e| tracing::debug!("no cover for the media controls: {e}"))
            .ok()?;
        Some(path)
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        if let Some(path) = &self.cover {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// What a media key or the system's player widget asks for.
fn action(e: MediaControlEvent) -> Option<MediaAction> {
    let by = |d: SeekDirection, s: f64| match d {
        SeekDirection::Forward => s,
        SeekDirection::Backward => -s,
    };
    Some(MediaAction::Command(match e {
        MediaControlEvent::Play => Command::Play,
        MediaControlEvent::Pause => Command::Pause,
        MediaControlEvent::Toggle => Command::TogglePause,
        MediaControlEvent::Next => Command::Next,
        MediaControlEvent::Previous => Command::Previous,
        MediaControlEvent::Stop => Command::Stop,
        MediaControlEvent::Seek(d) => Command::SeekBy(by(d, 10.0)),
        MediaControlEvent::SeekBy(d, t) => Command::SeekBy(by(d, t.as_secs_f64())),
        MediaControlEvent::SetPosition(MediaPosition(p)) => Command::Seek(p.as_secs_f64()),
        MediaControlEvent::SetVolume(v) => Command::SetVolume((v.clamp(0.0, 1.0) * 100.0) as u8),
        MediaControlEvent::Quit => return Some(MediaAction::Quit),
        _ => return None,
    }))
}

/// Whether there is a session bus: without one, souvlaki fails in a thread of its own.
#[cfg(all(unix, not(target_os = "macos")))]
fn session_bus() -> bool {
    use std::path::Path;
    match std::env::var("DBUS_SESSION_BUS_ADDRESS") {
        Ok(address) => address
            .split(';')
            .filter_map(|a| a.strip_prefix("unix:path="))
            .all(|p| Path::new(p.split(',').next().unwrap_or(p)).exists()),
        Err(_) => {
            std::env::var("XDG_RUNTIME_DIR").is_ok_and(|d| Path::new(&d).join("bus").exists())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_become_commands() {
        assert_eq!(
            action(MediaControlEvent::Toggle),
            Some(MediaAction::Command(Command::TogglePause))
        );
        assert_eq!(
            action(MediaControlEvent::SeekBy(
                SeekDirection::Backward,
                Duration::from_secs(5)
            )),
            Some(MediaAction::Command(Command::SeekBy(-5.0)))
        );
        assert_eq!(
            action(MediaControlEvent::SetVolume(2.0)),
            Some(MediaAction::Command(Command::SetVolume(100)))
        );
        assert_eq!(action(MediaControlEvent::Quit), Some(MediaAction::Quit));
        assert_eq!(action(MediaControlEvent::OpenUri("x".into())), None);
    }
}

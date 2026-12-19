// SPDX-License-Identifier: GPL-3.0-only
//! The player bar: the song playing with its cover, where it is and how long it is, the controls, the volume, and the
//! note on songs that could not be played. Its state is its own: nothing outside this module reaches its fields.

use std::cell::RefCell;
use std::rc::Weak;
use std::time::Duration;

use infrasonic_core::engine::{Command, PlayState, RepeatMode, Snapshot, Track};
use slint::{ComponentHandle, Image, SharedString};

use super::{Desktop, clock, with};
use crate::ui::{App, Library, NowPlaying, Player, Repeat};

/// How long the position shown stays where it was moved to while the engine seeks.
const SEEK_HOLD: Duration = Duration::from_secs(2);
/// How long the note on a song that could not be played stays.
const UNPLAYABLE_NOTE: Duration = Duration::from_secs(12);

/// What the player bar shows and holds.
#[derive(Default)]
pub struct PlayerBar {
    /// The song the bar shows: id and favorite, and its cover.
    now: Option<(String, bool)>,
    cover: Option<String>,
    /// The length of the song playing, and where it was moved to and when, until the engine is there.
    duration: Option<f64>,
    seeking: Option<(f64, std::time::Instant)>,
    /// Takes the note on songs that could not be played away again.
    note: slint::Timer,
}

impl std::fmt::Debug for PlayerBar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlayerBar")
            .field("now", &self.now)
            .field("duration", &self.duration)
            .finish_non_exhaustive()
    }
}

impl PlayerBar {
    /// The id of the song the bar shows, if any.
    pub(super) fn now_id(&self) -> Option<&str> {
        self.now.as_ref().map(|(id, _)| id.as_str())
    }
}

/// The player bar's callbacks.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let player = app.global::<Player>();
    let w = on();
    player.on_previous(move || with(&w, |d| d.unless_live(Command::Previous)));
    let w = on();
    player.on_toggle(move || with(&w, |d| d.send(Command::TogglePause)));
    let w = on();
    player.on_seek_by(move |by| {
        with(&w, move |d| {
            if !d.live() {
                d.seek_by(by)
            }
        })
    });
    let w = on();
    player.on_next(move || with(&w, |d| d.unless_live(Command::Next)));
    let w = on();
    player.on_shuffle(move || with(&w, |d| d.send(Command::Shuffle)));
    let w = on();
    player.on_repeat_next(move || with(&w, |d| d.repeat_next()));
    let w = on();
    player.on_seek(move |at| {
        with(&w, move |d| {
            if !d.live() {
                d.seek(at)
            }
        })
    });
    let w = on();
    player.on_set_volume(move |v| with(&w, move |d| d.set_volume(v)));
    let w = on();
    player.on_star(move || with(&w, |d| d.star_now()));
    let w = on();
    player.on_open_album(move |id| with(&w, move |d| d.open(&id)));
    let w = on();
    player.on_open_artist(move |id| with(&w, move |d| d.open_artist(&id)));
    let w = on();
    player.on_show_song(move |album, song| with(&w, move |d| d.open_at(&album, &song)));
}

impl Desktop {
    /// Show the song `id` of the engine in the bar where it changed (another song, or starred or not): the radio
    /// learns of it first, as it did. Whether it changed.
    pub(super) fn follow_song(
        &mut self,
        app: &App,
        track: Option<&Track>,
        id: &str,
        starred: bool,
    ) -> bool {
        if self.bar.now.as_ref() == Some(&(id.to_string(), starred)) {
            return false;
        }
        self.bar.now = Some((id.to_string(), starred));
        self.show_live(id);
        self.show_stations();
        self.bar.cover = track.and_then(|t| t.cover_art.clone());
        let cover = self
            .bar
            .cover
            .clone()
            .and_then(|c| self.covers.get(&c))
            .unwrap_or_default();
        let text = |f: fn(&Track) -> Option<&str>| {
            SharedString::from(track.and_then(f).unwrap_or_default())
        };
        app.global::<Player>().set_now(NowPlaying {
            id: id.into(),
            title: text(|t| Some(&t.title)),
            artist: text(|t| Some(&t.artist)),
            album: text(|t| Some(&t.album)),
            artist_id: text(|t| t.artist_id.as_deref()),
            album_id: text(|t| t.album_id.as_deref()),
            starred,
            cover,
        });
        app.global::<Library>().set_playing(id.into());
        true
    }

    /// Show where the song playing is, how long it is, whether it plays, and the repeat mode.
    pub(super) fn follow_bar(&mut self, player: &Player<'_>, s: &Snapshot, has_song: bool) {
        player.set_playing(matches!(s.state, PlayState::Playing | PlayState::Buffering));
        self.bar.duration = s.duration;
        let duration = s.duration.unwrap_or(0.0);
        // Where the song was moved to, rather than where it was, until the engine is there.
        let position = match self.bar.seeking {
            Some((to, since)) if (s.position - to).abs() > 0.5 && since.elapsed() < SEEK_HOLD => to,
            _ => {
                self.bar.seeking = None;
                s.position
            }
        };
        player.set_progress(if duration > 0.0 {
            (position / duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        });
        player.set_position(if has_song {
            clock(position).into()
        } else {
            SharedString::new()
        });
        player.set_duration(if duration > 0.0 {
            clock(duration).into()
        } else {
            SharedString::new()
        });
        player.set_repeat(match s.repeat {
            RepeatMode::Off => Repeat::Off,
            RepeatMode::All => Repeat::All,
            RepeatMode::One => Repeat::One,
        });
    }

    /// Show the cover `id` in the bar, if it is the song's.
    pub(super) fn bar_cover(&self, app: &App, id: &str, image: &Image) {
        if self.bar.cover.as_deref() == Some(id) {
            let player = app.global::<Player>();
            let mut now = player.get_now();
            now.cover = image.clone();
            player.set_now(now);
        }
    }

    /// A song could not be played: a note over the player for a while, counting the songs that
    /// follow it into the same note.
    pub(super) fn unplayable(&mut self, title: String, damaged: bool) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let player = app.global::<Player>();
        player.set_unplayable_count(player.get_unplayable_count() + 1);
        player.set_unplayable(title.into());
        player.set_unplayable_damaged(damaged);
        let weak = self.app.clone();
        self.bar
            .note
            .start(slint::TimerMode::SingleShot, UNPLAYABLE_NOTE, move || {
                if let Some(app) = weak.upgrade() {
                    app.global::<Player>().set_unplayable_count(0);
                }
            });
    }

    /// Go to `at` (0 to 1) of the song playing.
    pub fn seek(&mut self, at: f32) {
        if let Some(d) = self.bar.duration {
            self.seek_to(f64::from(at) * d);
        }
    }

    pub(super) fn seek_to(&mut self, seconds: f64) {
        self.bar.seeking = Some((seconds, std::time::Instant::now()));
        self.send(Command::Seek(seconds));
        if let Some(app) = self.ui() {
            let player = app.global::<Player>();
            if let Some(d) = self.bar.duration.filter(|d| *d > 0.0) {
                player.set_progress((seconds / d).clamp(0.0, 1.0) as f32);
            }
            player.set_position(clock(seconds).into());
        }
    }

    pub fn repeat_next(&self) {
        self.session
            .send(Command::SetRepeat(match self.session.snapshot().repeat {
                RepeatMode::Off => RepeatMode::All,
                RepeatMode::All => RepeatMode::One,
                RepeatMode::One => RepeatMode::Off,
            }));
    }

    /// Back (`by` < 0) or forward by the seek step.
    pub fn seek_by(&mut self, by: i32) {
        let step = f64::from(self.config.playback.seek_step);
        self.send(Command::SeekBy(f64::from(by.signum()) * step));
    }

    pub fn set_volume(&mut self, volume: f32) {
        let v = (volume.clamp(0.0, 1.0) * 100.0).round() as u8;
        self.session.send(Command::SetVolume(v));
        self.config.playback.volume = v;
        self.save();
        if let Some(app) = self.ui() {
            app.global::<Player>().set_volume(volume);
        }
    }

    pub fn star_now(&mut self) {
        if let Some((id, on)) = self.bar.now.clone().filter(|(id, _)| !id.is_empty()) {
            self.star(&id, !on);
        }
    }
}

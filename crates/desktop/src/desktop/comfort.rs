// SPDX-License-Identifier: GPL-3.0-only
//! Speed, sleep timer and bookmarks (PLAY-speed, PLAY-sleep, LIB-bookmarks): music and spoken word each play at a
//! speed of their own, the sleep timer fades out and pauses (`core::comfort`), and bookmarks are kept on the server.
//! Its state is its own: nothing outside this module reaches its fields.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use infrasonic_core::comfort::{SPEEDS, SleepTimer, is_spoken, speed_label};
use infrasonic_core::diagnostics::now_ms;
use infrasonic_core::engine::{Command, PlayState, Snapshot};
use infrasonic_subsonic as ss;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use super::{Desktop, Msg, clock, with};
use crate::ui::{App, Ask, BookmarkRow, Comfort, Library, View};

/// What comes back to speed, sleep timer and bookmarks.
#[derive(Debug)]
pub enum ComfortMsg {
    /// The bookmarks on the server.
    Bookmarks(u64, Result<Vec<ss::Bookmark>, String>),
}

/// What the player keeps of speed, sleep timer and bookmarks.
pub struct Comforts {
    sleep: SleepTimer,
    /// The sleep timer lowered the volume.
    faded: bool,
    /// The song the speed was set for, and whether it is spoken word.
    speed_of: Option<String>,
    spoken: bool,
    bookmarks: Vec<ss::Bookmark>,
    rows: Rc<VecModel<BookmarkRow>>,
    /// Where to go once this song plays (a bookmark played).
    seek: Option<(String, f64)>,
    /// The bookmark a note is asked for.
    noting: Option<usize>,
}

impl Default for Comforts {
    fn default() -> Self {
        Self {
            sleep: SleepTimer::new(SleepTimer::FADE_MS),
            faded: false,
            speed_of: None,
            spoken: false,
            bookmarks: Vec::new(),
            rows: Rc::default(),
            seek: None,
            noting: None,
        }
    }
}

impl std::fmt::Debug for Comforts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Comforts")
            .field("sleep", &self.sleep)
            .field("spoken", &self.spoken)
            .field("bookmarks", &self.bookmarks.len())
            .finish_non_exhaustive()
    }
}

/// The callbacks of speed, sleep timer and bookmarks, and the way to the bookmarks.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let comfort = app.global::<Comfort>();
    let w = on();
    comfort.on_set_speed(move |i| with(&w, move |d| d.set_speed(i as usize)));
    let w = on();
    comfort.on_set_sleep(move |m| with(&w, move |d| d.set_sleep(m)));
    let w = on();
    comfort.on_bookmark(move || with(&w, |d| d.bookmark_now()));
    let w = on();
    comfort.on_open_album(move || with(&w, |d| d.open_playing(false)));
    let w = on();
    comfort.on_open_artist(move || with(&w, |d| d.open_playing(true)));
    let w = on();
    comfort.on_play_bookmark(move |i| with(&w, move |d| d.play_bookmark(i as usize)));
    let w = on();
    comfort.on_edit_bookmark(move |i| with(&w, move |d| d.edit_bookmark(i as usize)));
    let w = on();
    comfort.on_remove_bookmark(move |i| with(&w, move |d| d.remove_bookmark(i as usize)));
    let w = on();
    comfort.on_wants_cover(move |i| with(&w, move |d| d.bookmark_wants_cover(i as usize)));
    let w = on();
    app.global::<Library>()
        .on_show_bookmarks(move || with(&w, |d| d.show_bookmarks()));
}

impl Desktop {
    pub(super) fn comfort_msg(&mut self, msg: ComfortMsg) {
        match msg {
            ComfortMsg::Bookmarks(n, r) if n == self.asked.list => self.bookmarks(r),
            // An answer to a question asked again since.
            ComfortMsg::Bookmarks(..) => {}
        }
    }

    /// Follow the engine: the speed of the song playing, the sleep timer, and a bookmark's position to go to.
    pub(super) fn comfort_tick(&mut self, s: &Snapshot) {
        let track = s.current.as_ref().map(|e| &e.track);
        let id = track.map(|t| t.id.clone());
        if id != self.comfort.speed_of {
            self.comfort.spoken =
                track.is_some_and(|t| is_spoken(None, t.genre.as_deref(), t.duration, 0));
            self.comfort.speed_of = id.clone();
            self.session.send(Command::SetSpeed(self.speed()));
            self.show_comfort();
        }
        if let Some((at, position)) = self.comfort.seek.clone()
            && id.as_deref() == Some(at.as_str())
            && s.state == PlayState::Playing
        {
            self.comfort.seek = None;
            self.session.send(Command::Seek(position));
        }
        if matches!(s.state, PlayState::Paused | PlayState::Stopped) {
            let before = self.comfort.sleep.mode();
            self.comfort.sleep.on_paused();
            if before != self.comfort.sleep.mode() {
                self.show_comfort();
            }
        }
        if self.comfort.sleep.remaining(now_ms()).is_some() {
            let volume = self.config.playback.volume;
            match self.comfort.sleep.volume_at(now_ms()) {
                Some(share) if share < 1.0 => {
                    self.comfort.faded = true;
                    let v = (f32::from(volume) * share).round() as u8;
                    self.session.send(Command::SetVolume(v));
                }
                Some(_) => {}
                None => {
                    self.session.send(Command::Pause);
                    self.session.send(Command::SetVolume(volume));
                    self.comfort.faded = false;
                }
            }
            self.show_sleep();
        }
    }

    /// The speed of the song playing: music's or spoken word's.
    fn speed(&self) -> f32 {
        let p = &self.config.playback;
        if self.comfort.spoken {
            p.speed_spoken
        } else {
            p.speed_music
        }
    }

    pub(super) fn show_comfort(&self) {
        let Some(app) = self.ui() else { return };
        let c = app.global::<Comfort>();
        let comma = super::settings::language_code(self.config.appearance.language) == "de";
        let label = |speed: f32| {
            let text = speed_label(speed);
            SharedString::from(if comma { text.replace('.', ",") } else { text })
        };
        c.set_speeds(ModelRc::new(VecModel::from(
            SPEEDS.iter().map(|s| label(*s)).collect::<Vec<_>>(),
        )));
        let speed = self.speed();
        c.set_speed(
            (0..SPEEDS.len())
                .min_by(|&a, &b| {
                    (SPEEDS[a] - speed)
                        .abs()
                        .total_cmp(&(SPEEDS[b] - speed).abs())
                })
                .unwrap_or(1) as i32,
        );
        c.set_spoken(self.comfort.spoken);
        let playing = self.comfort.speed_of.as_ref();
        c.set_can_bookmark(playing.is_some_and(|id| self.catalogue().can(id).list));
        self.show_sleep();
    }

    fn show_sleep(&self) {
        let Some(app) = self.ui() else { return };
        let c = app.global::<Comfort>();
        let left = self
            .comfort
            .sleep
            .remaining(now_ms())
            .map_or(-1, |ms| ms.div_ceil(60_000) as i32);
        if c.get_sleep() != left {
            c.set_sleep(left);
        }
        c.set_sleep_end(self.comfort.sleep.mode() == infrasonic_core::comfort::Sleep::EndOfSong);
    }

    /// Show where the song playing is, for Keep position.
    pub(super) fn show_position(&self, seconds: f64) {
        if let Some(app) = self.ui() {
            app.global::<Comfort>().set_position(clock(seconds).into());
        }
    }

    pub fn set_speed(&mut self, i: usize) {
        let speed = SPEEDS.get(i).copied().unwrap_or(1.0);
        if self.comfort.spoken {
            self.config.playback.speed_spoken = speed;
        } else {
            self.config.playback.speed_music = speed;
        }
        self.save();
        self.session.send(Command::SetSpeed(speed));
        self.show_comfort();
    }

    /// Start the sleep timer for `minutes`; 0 stops it, -1 pauses at the end of the song.
    pub fn set_sleep(&mut self, minutes: i32) {
        let pause_after_off = match minutes {
            0 => self.comfort.sleep.cancel(),
            -1 => {
                self.comfort.sleep.end_of_song();
                self.session.send(Command::PauseAfterCurrent(true));
                false
            }
            m => self.comfort.sleep.start(now_ms(), m.unsigned_abs()),
        };
        if pause_after_off {
            self.session.send(Command::PauseAfterCurrent(false));
        }
        if self.comfort.faded {
            self.comfort.faded = false;
            self.session
                .send(Command::SetVolume(self.config.playback.volume));
        }
        self.show_sleep();
    }

    // ------------------------------------------------------------------ bookmarks

    /// Keep where the song playing is as a bookmark on the server.
    pub fn bookmark_now(&mut self) {
        let snapshot = self.session.snapshot();
        if let Some(entry) = snapshot.current {
            self.bookmark(entry.track.id, (snapshot.position * 1000.0) as u64);
        }
    }

    /// Keep `at` milliseconds into the song `id` as a bookmark, and show the bookmarks then.
    pub fn bookmark(&mut self, id: String, at: u64) {
        let Some(c) = self.client().filter(|_| self.catalogue().can(&id).list) else {
            return;
        };
        self.asked.list = self.ask(
            async move {
                c.create_bookmark(&id, at, None).await?;
                c.get_bookmarks().await
            },
            |n, r| Msg::Comfort(ComfortMsg::Bookmarks(n, r.map_err(|e| e.to_string()))),
        );
    }

    pub fn show_bookmarks(&mut self) {
        let Some(c) = self.client() else { return };
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            lib.set_view(View::Bookmarks);
            app.global::<Comfort>().set_bookmarks_loaded(false);
        }
        self.asked.list = self.ask(
            async move { c.get_bookmarks().await.map_err(|e| e.to_string()) },
            |n, r| Msg::Comfort(ComfortMsg::Bookmarks(n, r)),
        );
    }

    fn bookmarks(&mut self, r: Result<Vec<ss::Bookmark>, String>) {
        let mut bookmarks = self.answer(r);
        bookmarks.sort_by(|a, b| b.changed.cmp(&a.changed).then(b.created.cmp(&a.created)));
        self.comfort.bookmarks = bookmarks;
        let today = day_number(&now_date());
        let rows: Vec<BookmarkRow> = self
            .comfort
            .bookmarks
            .iter()
            .map(|b| {
                let s = &b.entry;
                let position = b.position as f64 / 1000.0;
                let duration = s.duration.map(f64::from).unwrap_or(0.0);
                let date = b.changed.as_deref().or(b.created.as_deref()).unwrap_or("");
                let (days, day, month) = match (day_number(date), today) {
                    (Some(d), Some(t)) => (
                        (t - d).max(0) as i32,
                        date.get(8..10).and_then(|d| d.parse().ok()).unwrap_or(0),
                        date.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(1),
                    ),
                    _ => (-1, 0, 1),
                };
                BookmarkRow {
                    id: s.id.as_str().into(),
                    title: s.title.as_str().into(),
                    artist: s.artist_name().into(),
                    comment: b.comment.clone().unwrap_or_default().into(),
                    album: s.album.clone().unwrap_or_default().into(),
                    cover: s
                        .cover_art
                        .as_deref()
                        .and_then(|c| self.covers.kept(c))
                        .unwrap_or_default(),
                    position: clock(position).into(),
                    duration: clock(duration).into(),
                    progress: if duration > 0.0 {
                        (position / duration).clamp(0.0, 1.0) as f32
                    } else {
                        0.0
                    },
                    days,
                    day,
                    month,
                }
            })
            .collect();
        self.comfort.rows.set_vec(rows);
        if let Some(app) = self.ui() {
            let c = app.global::<Comfort>();
            c.set_bookmarks(ModelRc::from(Rc::clone(&self.comfort.rows)));
            c.set_bookmarks_loaded(true);
        }
    }

    pub fn bookmark_wants_cover(&mut self, i: usize) {
        let cover = self
            .comfort
            .bookmarks
            .get(i)
            .and_then(|b| b.entry.cover_art.clone());
        if let Some(c) = cover
            && let Some(image) = self.covers.get(&c)
        {
            self.bookmark_cover(&c, &image);
        }
    }

    pub(super) fn bookmark_cover(&self, id: &str, image: &Image) {
        for (i, b) in self.comfort.bookmarks.iter().enumerate() {
            if b.entry.cover_art.as_deref() == Some(id)
                && let Some(mut row) = self.comfort.rows.row_data(i)
            {
                row.cover = image.clone();
                self.comfort.rows.set_row_data(i, row);
            }
        }
    }

    /// Play the bookmark's song from where it was kept.
    pub fn play_bookmark(&mut self, i: usize) {
        let Some(b) = self.comfort.bookmarks.get(i).cloned() else {
            return;
        };
        self.comfort.seek = Some((b.entry.id.clone(), b.position as f64 / 1000.0));
        self.play(&[b.entry], 0);
    }

    pub fn edit_bookmark(&mut self, i: usize) {
        let (Some(b), Some(app)) = (self.comfort.bookmarks.get(i), self.ui()) else {
            return;
        };
        self.comfort.noting = Some(i);
        let lib = app.global::<Library>();
        lib.set_ask_text(b.comment.clone().unwrap_or_default().into());
        lib.set_ask(Ask::NoteBookmark);
    }

    /// The note asked for: kept with the bookmark, at the same position.
    pub(super) fn note_bookmark(&mut self, text: String) {
        let Some(i) = self.comfort.noting.take() else {
            return;
        };
        let (Some(c), Some(b)) = (self.client(), self.comfort.bookmarks.get(i).cloned()) else {
            return;
        };
        self.asked.list = self.ask(
            async move {
                let note = Some(text.as_str()).filter(|t| !t.is_empty());
                c.create_bookmark(&b.entry.id, b.position, note).await?;
                c.get_bookmarks().await
            },
            |n, r| Msg::Comfort(ComfortMsg::Bookmarks(n, r.map_err(|e| e.to_string()))),
        );
    }

    pub fn remove_bookmark(&mut self, i: usize) {
        let Some(c) = self.client() else { return };
        if i >= self.comfort.bookmarks.len() {
            return;
        }
        let b = self.comfort.bookmarks.remove(i);
        self.comfort.rows.remove(i);
        self.asked.list = self.ask(
            async move {
                c.delete_bookmark(&b.entry.id).await?;
                c.get_bookmarks().await
            },
            |n, r| Msg::Comfort(ComfortMsg::Bookmarks(n, r.map_err(|e| e.to_string()))),
        );
    }

    /// The ⋯ menu's Go to album and Go to artist, for the song playing.
    pub fn open_playing(&mut self, artist: bool) {
        let snapshot = self.session.snapshot();
        let Some(t) = snapshot.current.map(|e| e.track) else {
            return;
        };
        match (artist, t.album_id, t.artist_id) {
            (false, Some(album), _) => self.open(&album),
            (true, _, Some(artist)) => self.open_artist(&artist),
            _ => {}
        }
    }
}

/// Today as "YYYY-MM-DD" (UTC).
pub(super) fn now_date() -> String {
    let days = (now_ms() / 86_400_000) as i64;
    let (y, m, d) = civil(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The days since 1970 of a date that starts "YYYY-MM-DD".
pub(super) fn day_number(date: &str) -> Option<i64> {
    let y: i64 = date.get(0..4)?.parse().ok()?;
    let m: i64 = date.get(5..7)?.parse().ok()?;
    let d: i64 = date.get(8..10)?.parse().ok()?;
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// The date of a day since 1970.
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_since_1970_both_ways() {
        assert_eq!(day_number("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(day_number("2026-12-13"), Some(20_800));
        assert_eq!(civil(20_800), (2026, 12, 13));
        assert_eq!(civil(day_number("2024-02-29").unwrap_or(0)), (2024, 2, 29));
        assert_eq!(day_number("not a date"), None);
    }
}

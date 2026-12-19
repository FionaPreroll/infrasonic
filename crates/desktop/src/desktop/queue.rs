// SPDX-License-Identifier: GPL-3.0-only
//! The queue beside the page and the lyrics of the song playing: the songs after the one playing, to play, remove,
//! move or clear, and the lyrics of the local library or the server, the line sung bright. Its state is its own:
//! nothing outside this module reaches its fields.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use infrasonic_core::engine::{Command, QueueEntry, Snapshot, Track};
use infrasonic_core::lyrics::Lyrics;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use super::{Desktop, Msg, clock, with};
use crate::ui::{App, Queue, QueueRow};

/// The queue as last shown and the lyrics of the song playing.
#[derive(Default)]
pub struct QueueView {
    /// The engine's queue as last shown, and the index of the song playing in it.
    shown: Option<(Arc<Vec<QueueEntry>>, Option<usize>)>,
    /// The songs after the one playing, and their covers.
    rows: Rc<VecModel<QueueRow>>,
    covers: Vec<Option<String>>,
    /// The lyrics shown and the song they are of.
    lyrics: Option<Lyrics>,
    lyrics_of: String,
    /// The number of the latest question for lyrics.
    asked: u64,
}

impl std::fmt::Debug for QueueView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QueueView")
            .field("rows", &self.rows.row_count())
            .field("lyrics_of", &self.lyrics_of)
            .finish_non_exhaustive()
    }
}

/// What comes back to the queue and the lyrics.
#[derive(Debug)]
pub enum QueueMsg {
    /// The lyrics of the song playing, if there are any.
    Lyrics(u64, Result<Option<Lyrics>, String>),
}

impl QueueView {
    /// The model of the songs after the one playing, for the window.
    pub(super) fn rows(&self) -> ModelRc<QueueRow> {
        ModelRc::from(Rc::clone(&self.rows))
    }

    /// The line of the lyrics sung at `ms` into the song `id`; -1 for none.
    fn line_at(&self, id: &str, ms: i64) -> i32 {
        self.lyrics
            .as_ref()
            .filter(|_| self.lyrics_of == id)
            .and_then(|l| l.line_at(ms))
            .map_or(-1, |i| i as i32)
    }

    /// Show the cover `id` on the songs after the one playing that have it (the cards' path of covers).
    pub(super) fn card_cover(&self, id: &str, image: &Image) {
        for (i, cover) in self.covers.iter().enumerate() {
            if let (Some(mut row), Some(_)) =
                (self.rows.row_data(i), cover.as_deref().filter(|c| *c == id))
            {
                row.cover = image.clone();
                self.rows.set_row_data(i, row);
            }
        }
    }
}

/// The queue's and the lyrics' callbacks.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let queue = app.global::<Queue>();
    let w = on();
    queue.on_play(move |i| with(&w, move |d| d.queue_play(i as usize)));
    let w = on();
    queue.on_remove(move |i| with(&w, move |d| d.queue_remove(i as usize)));
    let w = on();
    queue.on_move(move |i, to| with(&w, move |d| d.queue_move(i as usize, to as usize)));
    let w = on();
    queue.on_clear(move || with(&w, |d| d.queue_clear()));
    let w = on();
    queue.on_save(move || with(&w, |d| d.save_queue()));
    let w = on();
    queue.on_wants_cover(move |i| with(&w, move |d| d.queue_wants_cover(i as usize)));
    let w = on();
    queue.on_seek_line(move |i| with(&w, move |d| d.seek_line(i as usize)));
    let w = on();
    queue.on_lyrics_shown(move || with(&w, |d| d.lyrics_shown()));
}

impl Desktop {
    pub(super) fn queue_msg(&mut self, msg: QueueMsg) {
        match msg {
            QueueMsg::Lyrics(n, r) if n == self.queue.asked => self.show_lyrics(r),
            // An answer to a question asked again since.
            QueueMsg::Lyrics(..) => {}
        }
    }

    /// Show the songs after the one playing, where the queue changed.
    pub(super) fn follow_queue(&mut self, s: &Snapshot) {
        if self
            .queue
            .shown
            .as_ref()
            .is_some_and(|(q, i)| Arc::ptr_eq(q, &s.queue) && *i == s.current_index)
        {
            return;
        }
        self.queue.shown = Some((Arc::clone(&s.queue), s.current_index));
        let next = &s.queue[s.current_index.map_or(0, |i| i + 1).min(s.queue.len())..];
        self.queue.covers = next.iter().map(|e| e.track.cover_art.clone()).collect();
        self.queue.rows.set_vec(
            next.iter()
                .map(|e| QueueRow {
                    title: e.track.title.as_str().into(),
                    artist: e.track.artist.as_str().into(),
                    time: e.track.duration.map(clock).unwrap_or_default().into(),
                    cover: e
                        .track
                        .cover_art
                        .as_deref()
                        .and_then(|c| self.covers.kept(c))
                        .unwrap_or_default(),
                })
                .collect::<Vec<_>>(),
        );
        let seconds: f64 = next.iter().filter_map(|e| e.track.duration).sum();
        if let Some(app) = self.ui() {
            app.global::<Queue>()
                .set_minutes((seconds / 60.0).ceil() as i32);
        }
    }

    /// Light the line of the lyrics sung now.
    pub(super) fn follow_line(&self, app: &App, id: &str, s: &Snapshot) {
        let line = self.queue.line_at(id, (s.position * 1000.0) as i64);
        let queue = app.global::<Queue>();
        if queue.get_line() != line {
            queue.set_line(line);
        }
    }

    /// Where the songs after the one playing begin in the queue, and where it ends.
    fn next_range(&self) -> (usize, usize) {
        let s = self.session.snapshot();
        (s.current_index.map_or(0, |i| i + 1), s.queue.len())
    }

    /// The `i`th song after the one playing: play it, remove it, or move it to the `to`th place.
    pub fn queue_play(&self, i: usize) {
        self.send(Command::PlayIndex(self.next_range().0 + i));
    }

    pub fn queue_remove(&self, i: usize) {
        self.send(Command::Remove(self.next_range().0 + i));
    }

    pub fn queue_move(&self, i: usize, to: usize) {
        let first = self.next_range().0;
        self.send(Command::Move {
            from: first + i,
            to: first + to,
        });
    }

    /// Remove the songs after the one playing.
    pub fn queue_clear(&self) {
        let (first, end) = self.next_range();
        for i in (first..end).rev() {
            self.send(Command::Remove(i));
        }
    }

    pub fn queue_wants_cover(&mut self, i: usize) {
        if let Some(Some(cover)) = self.queue.covers.get(i).cloned()
            && let Some(image) = self.covers.get(&cover)
        {
            self.set_cover(&cover, &image);
        }
    }

    /// The lyrics are shown: ask for those of the song playing.
    pub fn lyrics_shown(&mut self) {
        if let Some(e) = self.session.snapshot().current {
            self.ask_lyrics(&e.track);
        }
    }

    /// Ask for the lyrics of `track`: of the local library, or of the server.
    pub(super) fn ask_lyrics(&mut self, track: &Track) {
        if self.queue.lyrics_of == track.id {
            return;
        }
        self.queue.lyrics_of = track.id.clone();
        self.queue.lyrics = None;
        if let Some(app) = self.ui() {
            let q = app.global::<Queue>();
            q.set_lines(ModelRc::default());
            q.set_line(-1);
            q.set_loading(true);
        }
        let (id, artist, title) = (track.id.clone(), track.artist.clone(), track.title.clone());
        let c = self.catalogue();
        self.queue.asked = self.ask(
            async move {
                c.lyrics(&id, &artist, &title)
                    .await
                    .map_err(|e| e.to_string())
            },
            |n, r| Msg::Queue(QueueMsg::Lyrics(n, r)),
        );
    }

    fn show_lyrics(&mut self, r: Result<Option<Lyrics>, String>) {
        let lyrics = r
            .inspect_err(|e| tracing::warn!("no lyrics: {e}"))
            .ok()
            .flatten();
        if let Some(app) = self.ui() {
            let q = app.global::<Queue>();
            q.set_loading(false);
            q.set_synced(lyrics.as_ref().is_some_and(|l| l.synced));
            q.set_lines(ModelRc::new(VecModel::from(
                lyrics
                    .iter()
                    .flat_map(|l| &l.lines)
                    .map(|l| SharedString::from(l.text.as_str()))
                    .collect::<Vec<_>>(),
            )));
        }
        self.queue.lyrics = lyrics;
    }

    /// Go to where the `i`th line of the lyrics is sung.
    pub fn seek_line(&mut self, i: usize) {
        if let Some(ms) = self
            .queue
            .lyrics
            .as_ref()
            .and_then(|l| l.lines.get(i))
            .and_then(|l| l.start_ms)
        {
            self.seek_to(ms.max(0) as f64 / 1000.0);
        }
    }
}

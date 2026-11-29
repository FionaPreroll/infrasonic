// SPDX-License-Identifier: GPL-3.0-only
//! The download queue: the songs waiting to be downloaded for offline use, per server.
//! [`crate::Infrasonic::run_downloads`] downloads them one after the other, so that no song is
//! fetched twice at once and songs queued meanwhile simply join. Songs asked for go before the
//! favorites the app keeps downloaded. The queue is saved after each change, so that it
//! survives a restart.

use std::collections::HashSet;
use std::path::PathBuf;

use infrasonic_core::subsonic::Child;
use serde::{Deserialize, Serialize};

use crate::types::Song;

/// The most songs waiting; more are not queued.
const MAX_SONGS: usize = 20_000;

/// The songs waiting to be downloaded (see [`crate::Infrasonic::queue_downloads`]).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DownloadQueue {
    /// In order: the songs asked for, then the favorites.
    pub songs: Vec<Song>,
    /// The song downloading now.
    pub current: Option<String>,
    /// Downloaded and failed since the queue was last empty.
    pub done: u32,
    pub failed: u32,
}

/// How [`crate::Infrasonic::run_downloads`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DownloadRun {
    /// No song is left.
    Done,
    /// Only favorites are left, and they wait for a network that is not metered.
    WaitForWifi,
    /// The server could not be reached; the song at hand stays queued.
    Retry,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    song: Child,
    /// Queued to keep the favorites downloaded, not asked for.
    favorite: bool,
}

#[derive(Debug)]
pub(crate) struct Queue {
    path: PathBuf,
    entries: Vec<Entry>,
    pub(crate) current: Option<String>,
    pub(crate) done: u32,
    pub(crate) failed: u32,
}

impl Queue {
    pub(crate) fn load(path: PathBuf) -> Self {
        let entries = crate::app::read_json(&path).unwrap_or_default();
        Self {
            path,
            entries,
            current: None,
            done: 0,
            failed: 0,
        }
    }

    fn save(&self) {
        if let Err(e) = crate::app::write_json(&self.path, &self.entries) {
            tracing::warn!("{e}");
        }
    }

    pub(crate) fn state(&self) -> DownloadQueue {
        DownloadQueue {
            songs: self.entries.iter().map(|e| Song::from(&e.song)).collect(),
            current: self.current.clone(),
            done: self.done,
            failed: self.failed,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// A new round of downloads counts from zero.
    fn restart_counts(&mut self) {
        if self.entries.is_empty() {
            (self.done, self.failed) = (0, 0);
        }
    }

    /// Queue songs asked for, after the others asked for and before the favorites. Songs that
    /// are `pinned` or waiting already are left out, but a waiting favorite moves up.
    pub(crate) fn add(&mut self, songs: Vec<Child>, pinned: &HashSet<String>) {
        self.restart_counts();
        for song in songs
            .into_iter()
            .filter(|s| !s.is_dir && !pinned.contains(&s.id))
        {
            match self.entries.iter().position(|e| e.song.id == song.id) {
                Some(i) if !self.entries[i].favorite => continue,
                Some(i) => drop(self.entries.remove(i)),
                None if self.entries.len() >= MAX_SONGS => break,
                None => {}
            }
            let at = self
                .entries
                .iter()
                .position(|e| e.favorite)
                .unwrap_or(self.entries.len());
            let entry = Entry {
                song,
                favorite: false,
            };
            self.entries.insert(at, entry);
        }
        self.save();
    }

    /// The favorites to keep downloaded: waiting favorites that are no longer among `songs`
    /// leave the queue, the others that are not `pinned` join at its end.
    pub(crate) fn set_favorites(&mut self, songs: Vec<Child>, pinned: &HashSet<String>) {
        let wanted: HashSet<&str> = songs.iter().map(|s| s.id.as_str()).collect();
        self.entries
            .retain(|e| !e.favorite || wanted.contains(e.song.id.as_str()));
        self.restart_counts();
        let mut queued: HashSet<String> = self.entries.iter().map(|e| e.song.id.clone()).collect();
        for song in songs {
            if self.entries.len() >= MAX_SONGS {
                break;
            }
            if !song.is_dir && !pinned.contains(&song.id) && queued.insert(song.id.clone()) {
                self.entries.push(Entry {
                    song,
                    favorite: true,
                });
            }
        }
        self.save();
    }

    pub(crate) fn remove(&mut self, ids: &[String]) {
        self.entries.retain(|e| !ids.contains(&e.song.id));
        self.save();
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.save();
    }

    /// The next song to download: the first, or without `favorites` the first asked for.
    pub(crate) fn next(&self, favorites: bool) -> Option<Child> {
        self.entries
            .iter()
            .find(|e| favorites || !e.favorite)
            .map(|e| e.song.clone())
    }

    /// A song was downloaded (`ok`) or failed for good; it leaves the queue.
    pub(crate) fn finish(&mut self, id: &str, ok: bool) {
        self.entries.retain(|e| e.song.id != id);
        if ok {
            self.done += 1;
        } else {
            self.failed += 1;
        }
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Child {
        Child {
            id: id.into(),
            title: format!("Song {id}"),
            ..Default::default()
        }
    }

    fn ids(q: &Queue) -> Vec<String> {
        q.state().songs.into_iter().map(|s| s.id).collect()
    }

    fn queue(dir: &tempfile::TempDir) -> Queue {
        Queue::load(dir.path().join("downloads/server.json"))
    }

    #[test]
    fn songs_asked_for_go_before_the_favorites_and_never_twice() {
        let dir = tempfile::tempdir().unwrap();
        let mut q = queue(&dir);
        let pinned = HashSet::from(["p".to_string()]);
        q.set_favorites(vec![song("f1"), song("f2"), song("p")], &pinned);
        q.add(vec![song("a1"), song("a2"), song("p")], &pinned);
        q.add(vec![song("a1"), song("f2"), song("a3")], &pinned);
        assert_eq!(ids(&q), ["a1", "a2", "f2", "a3", "f1"]);
        // Starring again changes nothing; the favorite asked for stays asked for.
        q.set_favorites(vec![song("f1"), song("f2")], &pinned);
        assert_eq!(ids(&q), ["a1", "a2", "f2", "a3", "f1"]);
        assert_eq!(q.next(true).unwrap().id, "a1");
    }

    #[test]
    fn favorites_wait_for_wifi_and_leave_when_unstarred() {
        let dir = tempfile::tempdir().unwrap();
        let mut q = queue(&dir);
        let none = HashSet::new();
        q.set_favorites(vec![song("f1"), song("f2"), song("f3")], &none);
        assert!(q.next(false).is_none());
        assert_eq!(q.next(true).unwrap().id, "f1");
        q.set_favorites(vec![song("f3"), song("f4")], &none);
        assert_eq!(ids(&q), ["f3", "f4"]);
        q.add(vec![song("a")], &none);
        assert_eq!(q.next(false).unwrap().id, "a");
        q.set_favorites(vec![], &none);
        assert_eq!(ids(&q), ["a"]);
    }

    #[test]
    fn counts_start_again_with_a_new_round_and_the_queue_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let none = HashSet::new();
        let mut q = queue(&dir);
        q.add(vec![song("a"), song("b"), song("c"), song("d")], &none);
        q.finish("a", true);
        q.finish("b", false);
        q.remove(&["c".into()]);
        assert_eq!((q.done, q.failed), (1, 1));
        q.add(vec![song("e")], &none);
        assert_eq!((q.done, q.failed), (1, 1));
        assert_eq!(ids(&queue(&dir)), ["d", "e"]);
        q.clear();
        q.add(vec![song("f")], &none);
        assert_eq!((q.done, q.failed), (0, 0));
        assert_eq!(ids(&queue(&dir)), ["f"]);
    }
}

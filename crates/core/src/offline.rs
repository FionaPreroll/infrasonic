// SPDX-License-Identifier: GPL-3.0-only
//! Songs kept offline: the queue of songs waiting to be downloaded, per server, and the
//! favourites kept offline by themselves. [`Downloads::run`] downloads the songs one after the
//! other, so that no song is fetched twice at once and songs queued meanwhile simply join. Songs
//! asked for go before the favourites. Songs that fail stay, set aside until they are tried
//! again. The queue is saved after each change, so that it survives a restart. Playlists kept
//! offline are remembered by their songs, so that songs added to them later follow
//! ([`Downloads::keep_playlist`]).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use infrasonic_subsonic::Child;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::Session;
use crate::cache::AudioCache;
use crate::http::Failure;

/// The most songs waiting; more are not queued.
const MAX_SONGS: usize = 20_000;

/// The songs waiting to be downloaded, as [`Downloads::state`] tells.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// In order: the songs asked for, then the favourites.
    pub songs: Vec<Child>,
    /// The song downloading now.
    pub current: Option<String>,
    /// Downloaded and failed since the queue was last empty.
    pub done: u32,
    pub failed: u32,
    /// The songs that could not be downloaded, until they are tried again
    /// ([`Downloads::retry`]).
    pub failed_songs: Vec<Child>,
}

/// A playlist kept offline: its name and its songs as last seen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptPlaylist {
    pub id: String,
    pub name: String,
    pub songs: Vec<String>,
}

/// The most playlists kept offline that are remembered.
const MAX_PLAYLISTS: usize = 1_000;

/// How [`Downloads::run`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run {
    /// No song is left.
    Done,
    /// Only favourites are left, and they wait for a network that is not metered.
    WaitForWifi,
    /// The server could not be reached; the song at hand stays queued.
    Retry,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    song: Child,
    /// Queued to keep the favourites downloaded, not asked for.
    favorite: bool,
    /// Could not be downloaded: set aside until it is tried again.
    #[serde(default)]
    failed: bool,
}

#[derive(Debug)]
struct Queue {
    path: PathBuf,
    entries: Vec<Entry>,
    current: Option<String>,
    done: u32,
    failed: u32,
}

impl Queue {
    fn load(path: PathBuf) -> Self {
        let entries = read_json(&path).unwrap_or_default();
        Self {
            path,
            entries,
            current: None,
            done: 0,
            failed: 0,
        }
    }

    fn save(&self) {
        if let Err(e) = write_json(&self.path, &self.entries) {
            tracing::warn!("cannot write {}: {e}", self.path.display());
        }
    }

    fn state(&self) -> State {
        let songs = |failed: bool| {
            self.entries
                .iter()
                .filter(|e| e.failed == failed)
                .map(|e| e.song.clone())
                .collect()
        };
        State {
            songs: songs(false),
            current: self.current.clone(),
            done: self.done,
            failed: self.failed,
            failed_songs: songs(true),
        }
    }

    /// Whether no song waits (failed ones do not).
    fn is_empty(&self) -> bool {
        self.entries.iter().all(|e| e.failed)
    }

    /// A new round of downloads counts from zero.
    fn restart_counts(&mut self) {
        if self.is_empty() {
            (self.done, self.failed) = (0, 0);
        }
    }

    /// Queue songs asked for, after the others asked for and before the favourites. Songs that
    /// are `pinned` or waiting already are left out, but a waiting favourite moves up, and a
    /// failed song is tried again.
    fn add(&mut self, songs: Vec<Child>, pinned: &HashSet<String>) {
        self.restart_counts();
        for song in songs
            .into_iter()
            .filter(|s| !s.is_dir && !pinned.contains(&s.id))
        {
            match self.entries.iter().position(|e| e.song.id == song.id) {
                Some(i) if !self.entries[i].favorite && !self.entries[i].failed => continue,
                Some(i) => {
                    if self.entries.remove(i).failed {
                        self.failed = self.failed.saturating_sub(1);
                    }
                }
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
                failed: false,
            };
            self.entries.insert(at, entry);
        }
        self.save();
    }

    /// The favourites to keep downloaded: queued favourites that are no longer among `songs`
    /// leave the queue, failed ones are tried again, the others that are not `pinned` join at
    /// its end.
    fn set_favorites(&mut self, songs: Vec<Child>, pinned: &HashSet<String>) {
        let wanted: HashSet<&str> = songs.iter().map(|s| s.id.as_str()).collect();
        self.entries
            .retain(|e| !e.favorite || wanted.contains(e.song.id.as_str()));
        self.restart_counts();
        self.retry_where(|e| e.favorite);
        let mut queued: HashSet<String> = self.entries.iter().map(|e| e.song.id.clone()).collect();
        for song in songs {
            if self.entries.len() >= MAX_SONGS {
                break;
            }
            if !song.is_dir && !pinned.contains(&song.id) && queued.insert(song.id.clone()) {
                self.entries.push(Entry {
                    song,
                    favorite: true,
                    failed: false,
                });
            }
        }
        self.save();
    }

    fn remove(&mut self, ids: &[String]) {
        self.entries.retain(|e| !ids.contains(&e.song.id));
        self.save();
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.save();
    }

    /// Try the failed songs again.
    fn retry(&mut self) {
        self.restart_counts();
        self.retry_where(|_| true);
        self.save();
    }

    /// The failed songs `which` picks wait again, and no longer count as failed.
    fn retry_where(&mut self, which: impl Fn(&Entry) -> bool) {
        for e in self.entries.iter_mut().filter(|e| e.failed && which(e)) {
            e.failed = false;
            self.failed = self.failed.saturating_sub(1);
        }
    }

    /// The next song to download: the first waiting, or without `favourites` the first asked
    /// for.
    fn next(&self, favorites: bool) -> Option<Child> {
        self.entries
            .iter()
            .find(|e| !e.failed && (favorites || !e.favorite))
            .map(|e| e.song.clone())
    }

    /// A song was downloaded (`ok`) and leaves the queue, or it failed for good and waits for
    /// a retry.
    fn finish(&mut self, id: &str, ok: bool) {
        if ok {
            self.entries.retain(|e| e.song.id != id);
            self.done += 1;
        } else {
            for e in self.entries.iter_mut().filter(|e| e.song.id == id) {
                e.failed = true;
            }
            self.failed += 1;
        }
        self.save();
    }
}

/// The songs kept offline for one server: the download queue and the favourites that
/// [`Downloads::keep_favorites`] downloaded by itself.
#[derive(Debug)]
pub struct Downloads {
    queue: Mutex<Queue>,
    auto_path: PathBuf,
    /// Songs downloaded or queued because they are favourites; they go when unstarred.
    auto: Mutex<HashSet<String>>,
    playlists_path: PathBuf,
    playlists: Mutex<Vec<KeptPlaylist>>,
}

impl Downloads {
    /// The queue of `server` (see [`crate::cache::server_key`]) under `data_dir`.
    pub fn open(data_dir: &Path, server: &str) -> Self {
        let dir = data_dir.join("downloads");
        let auto_path = dir.join(format!("{server}.favorites.json"));
        let playlists_path = dir.join(format!("{server}.playlists.json"));
        let mut playlists: Vec<KeptPlaylist> = read_json(&playlists_path).unwrap_or_default();
        playlists.truncate(MAX_PLAYLISTS);
        Self {
            queue: Mutex::new(Queue::load(dir.join(format!("{server}.json")))),
            auto: Mutex::new(read_json(&auto_path).unwrap_or_default()),
            auto_path,
            playlists_path,
            playlists: Mutex::new(playlists),
        }
    }

    /// The playlists kept offline, in the order they were kept.
    pub fn playlists(&self) -> Vec<KeptPlaylist> {
        self.playlists.lock().clone()
    }

    /// Keep the playlist `id` offline with `songs`, or bring it up to date: songs not kept yet
    /// are queued, and the playlist is remembered with them, so that songs added later follow
    /// once it is seen again ([`Downloads::playlist_seen`]).
    pub fn keep_playlist(&self, id: &str, name: &str, songs: Vec<Child>, cache: &AudioCache) {
        {
            let mut lists = self.playlists.lock();
            let kept = KeptPlaylist {
                id: id.to_string(),
                name: name.to_string(),
                songs: {
                    // A song a playlist holds twice is kept once.
                    let mut seen = std::collections::HashSet::new();
                    songs
                        .iter()
                        .filter(|s| seen.insert(s.id.as_str()))
                        .map(|s| s.id.clone())
                        .collect()
                },
            };
            match lists.iter().position(|p| p.id == id) {
                Some(at) => lists[at] = kept,
                None if lists.len() < MAX_PLAYLISTS => lists.push(kept),
                None => return,
            }
            self.save_playlists(&lists);
        }
        self.add(songs, cache);
    }

    /// The playlist `id` as the server has it now: where it is kept offline, its new songs are
    /// queued and its name and songs remembered. Whether it is kept.
    pub fn playlist_seen(
        &self,
        id: &str,
        name: &str,
        songs: Vec<Child>,
        cache: &AudioCache,
    ) -> bool {
        let kept = self.playlists.lock().iter().any(|p| p.id == id);
        if kept {
            self.keep_playlist(id, name, songs, cache);
        }
        kept
    }

    /// Stop keeping the playlist `id` offline; the ids of its songs that no other playlist kept
    /// offline holds, for the caller to remove (the songs themselves stay until then).
    pub fn unkeep_playlist(&self, id: &str) -> Vec<String> {
        let mut lists = self.playlists.lock();
        let Some(at) = lists.iter().position(|p| p.id == id) else {
            return Vec::new();
        };
        let gone = lists.remove(at);
        self.save_playlists(&lists);
        let others: HashSet<&str> = lists
            .iter()
            .flat_map(|p| p.songs.iter().map(String::as_str))
            .collect();
        gone.songs
            .into_iter()
            .filter(|s| !others.contains(s.as_str()))
            .collect()
    }

    fn save_playlists(&self, lists: &[KeptPlaylist]) {
        if let Err(e) = write_json(&self.playlists_path, &lists) {
            tracing::warn!("cannot write {}: {e}", self.playlists_path.display());
        }
    }

    pub fn state(&self) -> State {
        self.queue.lock().state()
    }

    /// Whether no song waits (failed ones do not).
    pub fn is_empty(&self) -> bool {
        self.queue.lock().is_empty()
    }

    /// Queue songs for offline use, after the others asked for and before the favourites.
    /// Songs of the local library, folders and songs kept offline or waiting already are left
    /// out; a song that failed is tried again.
    pub fn add(&self, songs: Vec<Child>, cache: &AudioCache) {
        let songs = songs.into_iter().filter(|s| !crate::is_local(&s.id));
        self.queue.lock().add(songs.collect(), &pinned(cache));
    }

    /// Keep the `starred` songs offline: those not kept yet join the end of the queue, and
    /// those this downloaded before and that are no longer starred are removed. Songs kept
    /// offline by hand are never removed.
    pub fn keep_favorites(&self, starred: Vec<Child>, cache: &AudioCache) {
        let pinned = pinned(cache);
        let wanted: HashSet<&str> = starred.iter().map(|s| s.id.as_str()).collect();
        let mut auto = self.auto.lock();
        for id in auto
            .iter()
            .filter(|id| !wanted.contains(id.as_str()) && pinned.contains(*id))
        {
            cache.unpin(id);
        }
        auto.retain(|id| wanted.contains(id.as_str()) && pinned.contains(id));
        auto.extend(
            wanted
                .iter()
                .filter(|id| !pinned.contains(**id))
                .map(|id| id.to_string()),
        );
        if let Err(e) = write_json(&self.auto_path, &*auto) {
            tracing::warn!("cannot write {}: {e}", self.auto_path.display());
        }
        self.queue.lock().set_favorites(starred, &pinned);
    }

    /// Stop keeping the favourites offline: the waiting ones leave the queue, the downloaded
    /// ones stay.
    pub fn stop_favorites(&self, cache: &AudioCache) {
        self.queue.lock().set_favorites(Vec::new(), &pinned(cache));
    }

    /// Songs the Android app kept offline as favourites before this kept them.
    pub fn adopt_favorites(&self, ids: Vec<String>) {
        let mut auto = self.auto.lock();
        auto.extend(ids);
        if let Err(e) = write_json(&self.auto_path, &*auto) {
            tracing::warn!("cannot write {}: {e}", self.auto_path.display());
        }
    }

    /// Take songs out of the queue (one downloading now still finishes).
    pub fn remove(&self, ids: &[String]) {
        self.queue.lock().remove(ids);
    }

    /// Empty the queue. Dropping [`Downloads::run`] stops the song at hand.
    pub fn clear(&self) {
        self.queue.lock().clear();
    }

    /// Queue the songs that could not be downloaded again.
    pub fn retry(&self) {
        self.queue.lock().retry();
    }

    /// Download the queued songs one after the other until none waits; without `favorites`
    /// (on a metered network) the favourites wait. Each song arrives as
    /// [`crate::SessionEvent::Pinned`], and `changed` is called whenever the queue changes;
    /// songs that fail are set aside for [`Downloads::retry`]. Dropping the future stops the
    /// download at hand, and the song stays queued. Run it once at a time.
    pub async fn run(
        &self,
        session: &Session,
        favorites: bool,
        changed: &(dyn Fn() + Sync),
    ) -> Run {
        loop {
            let next = self.queue.lock().next(favorites);
            let Some(song) = next else {
                return if self.is_empty() {
                    Run::Done
                } else {
                    Run::WaitForWifi
                };
            };
            let id = song.id.clone();
            let _current = Current::new(self, &id, changed);
            match session.pin_song(song).await {
                Ok(()) => self.queue.lock().finish(&id, true),
                Err(Failure::Final(e)) => {
                    tracing::warn!("could not download {id}: {e}");
                    self.queue.lock().finish(&id, false);
                }
                Err(Failure::Again(e)) => {
                    tracing::info!("downloads wait for the server: {e}");
                    return Run::Retry;
                }
            }
        }
    }
}

/// Marks the song downloading now, until dropped (also when the run is).
struct Current<'a> {
    downloads: &'a Downloads,
    changed: &'a (dyn Fn() + Sync),
}

impl<'a> Current<'a> {
    fn new(downloads: &'a Downloads, id: &str, changed: &'a (dyn Fn() + Sync)) -> Self {
        downloads.queue.lock().current = Some(id.to_string());
        changed();
        Self { downloads, changed }
    }
}

impl Drop for Current<'_> {
    fn drop(&mut self) {
        self.downloads.queue.lock().current = None;
        (self.changed)();
    }
}

fn pinned(cache: &AudioCache) -> HashSet<String> {
    cache.pinned().into_iter().map(|s| s.id).collect()
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes)
        .inspect_err(|e| tracing::warn!("ignoring {}: {e}", path.display()))
        .ok()
}

/// Write a file atomically (temporary file + rename), creating its directory.
fn write_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.part");
    std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
    std::fs::rename(&tmp, path)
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

    /// A cache in `dir` where `ids` are pinned.
    fn cache(dir: &tempfile::TempDir, ids: &[&str]) -> AudioCache {
        let pinned = dir.path().join("pinned/server");
        std::fs::create_dir_all(&pinned).unwrap();
        let cache = AudioCache::new(dir.path(), dir.path(), "server", 0);
        for id in ids {
            std::fs::write(pinned.join(id), b"audio").unwrap();
            cache.note_pin(&song(id));
        }
        cache
    }

    #[test]
    fn playlists_kept_offline_follow_their_songs_and_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache(&dir, &["a"]);
        let d = Downloads::open(dir.path(), "server");
        d.keep_playlist("p1", "Mix", vec![song("a"), song("b")], &cache);
        d.keep_playlist("p2", "Other", vec![song("b")], &cache);
        assert_eq!(ids(&d.queue.lock()), ["b"], "a is kept already");
        // Seen again with a new song and a new name: the song follows.
        assert!(d.playlist_seen("p1", "Mix 2", vec![song("a"), song("b"), song("c")], &cache));
        assert!(!d.playlist_seen("p3", "Never kept", vec![song("d")], &cache));
        assert_eq!(ids(&d.queue.lock()), ["b", "c"]);
        let d = Downloads::open(dir.path(), "server");
        let lists = d.playlists();
        assert_eq!(lists.len(), 2);
        assert_eq!((lists[0].name.as_str(), lists[0].songs.len()), ("Mix 2", 3));
        // b is in the other playlist too: it stays.
        assert_eq!(d.unkeep_playlist("p1"), ["a", "c"]);
        assert_eq!(d.unkeep_playlist("p1"), Vec::<String>::new());
        assert_eq!(d.playlists().len(), 1);
    }

    #[test]
    fn favorites_kept_offline_go_when_unstarred_but_songs_kept_by_hand_stay() {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache(&dir, &["hand", "f1"]);
        let d = Downloads::open(dir.path(), "server");
        d.add(vec![song("a"), song("local:x")], &cache);
        d.keep_favorites(vec![song("hand"), song("f1"), song("f2")], &cache);
        assert_eq!(ids(&d.queue.lock()), ["a", "f2"]);
        // f2 is downloaded; then f2 and hand are unstarred, f3 starred.
        std::fs::write(dir.path().join("pinned/server/f2"), b"audio").unwrap();
        cache.note_pin(&song("f2"));
        d.queue.lock().finish("f2", true);
        // Kept over a restart.
        let d = Downloads::open(dir.path(), "server");
        d.keep_favorites(vec![song("f1"), song("f3")], &cache);
        let pinned: Vec<String> = cache.pinned().into_iter().map(|s| s.id).collect();
        assert_eq!(pinned, ["hand", "f1"]);
        assert_eq!(ids(&d.queue.lock()), ["a", "f3"]);
        // Off: the waiting favourites go, the downloaded ones stay.
        d.stop_favorites(&cache);
        assert_eq!(ids(&d.queue.lock()), ["a"]);
        assert_eq!(cache.pinned().len(), 2);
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
        // Starring again changes nothing; the favourite asked for stays asked for.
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
    fn failed_songs_wait_for_a_retry() {
        let dir = tempfile::tempdir().unwrap();
        let none = HashSet::new();
        let mut q = queue(&dir);
        q.add(vec![song("a"), song("b")], &none);
        q.set_favorites(vec![song("f")], &none);
        q.finish("a", false);
        q.finish("f", false);
        assert_eq!(ids(&q), ["b"]);
        assert_eq!(q.next(true).unwrap().id, "b");
        q.finish("b", true);
        assert!(q.is_empty() && q.next(true).is_none());
        // Kept over a restart.
        let failed = |q: &Queue| -> Vec<String> {
            q.state().failed_songs.into_iter().map(|s| s.id).collect()
        };
        let mut q = queue(&dir);
        assert_eq!(failed(&q), ["a", "f"]);
        // Asking again tries a song again, as does the favourites sync; "Try again" all.
        q.add(vec![song("a")], &none);
        assert_eq!(ids(&q), ["a"]);
        assert_eq!(failed(&q), ["f"]);
        q.set_favorites(vec![song("f")], &none);
        q.add(vec![song("c")], &none);
        assert_eq!(ids(&q), ["a", "c", "f"]);
        q.finish("a", false);
        q.finish("f", false);
        assert_eq!((ids(&q), q.done, q.failed), (vec!["c".to_string()], 0, 2));
        // Tried again, they count once they end again.
        q.retry();
        assert_eq!(ids(&q), ["a", "c", "f"]);
        assert_eq!((q.done, q.failed), (0, 0));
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

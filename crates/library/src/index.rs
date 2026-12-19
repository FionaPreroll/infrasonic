// SPDX-License-Identifier: GPL-3.0-only
//! The songs of the library on disk ([redb](https://docs.rs/redb)) and in memory, and the scan
//! that keeps them current.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek};
use std::path::Path;

use redb::{Database, ReadableDatabase as _, ReadableTable as _, TableDefinition};
use serde::{Deserialize, Serialize};

use crate::tags::{self, Tags};
use crate::{Error, Result};

/// Song id → [`Song`] as JSON.
const SONGS: TableDefinition<&str, &[u8]> = TableDefinition::new("songs");
/// `root \0 path` → [`Entry`] as JSON of the covers and lyrics beside the songs.
const SIDECARS: TableDefinition<&str, &[u8]> = TableDefinition::new("sidecars");
/// `"version"` → [`VERSION`]: an index of another version is scanned again from scratch.
const META: TableDefinition<&str, u32> = TableDefinition::new("meta");
/// 2: songs note why their tags could not be read ([`Song::unreadable`]). 3: tags are cleaned by
/// `infrasonic_text`, without the marks that turn text around. An index of version 1 or 2 keeps
/// its songs, and the next scan reads every file once more.
const VERSION: u32 = 3;
/// Songs read between two commits of a scan, so that a scan cut short keeps most of its work.
const COMMIT_EVERY: usize = 500;
/// The most songs a library holds; a listing beyond it is cut off.
pub const MAX_SONGS: usize = 200_000;
/// The longest relative path or location taken, in bytes.
const MAX_PATH: usize = 4096;

/// A file as the platform lists it, before its tags are read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The library folder it was found in: a path, or a document tree URI on Android.
    pub root: String,
    /// Where it lies below `root`, with `/` between the folders: `Artist/Album/01 - Song.mp3`.
    pub path: String,
    /// How the platform opens it again: a path, or a document URI.
    pub location: String,
    pub size: u64,
    /// Last change, in milliseconds since 1970 (as the platform reports it).
    pub modified: i64,
}

/// A song of the library: where it is and what its tags say.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Song {
    pub id: String,
    pub entry: Entry,
    pub tags: Tags,
    /// When the scan first found it, in milliseconds since 1970.
    pub added: i64,
    /// Why its tags could not be read; it is in the library with what its path says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unreadable: Option<String>,
}

/// The id of a song: `local:` and a hash of its library folder and path. It stays when the tags
/// change and changes when the file moves.
pub fn song_id(root: &str, path: &str) -> String {
    format!(
        "local:{:016x}",
        fnv1a([root.as_bytes(), b"\0", path.as_bytes()])
    )
}

/// FNV-1a, enough to tell songs apart; not a security feature.
pub(crate) fn fnv1a<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in parts.into_iter().flatten() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// What a scan changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    pub unchanged: usize,
    /// Files whose tags could not be read: they are in the library with what their path says.
    pub unreadable: Vec<String>,
}

/// The library's songs, kept in a database file and in memory.
#[derive(Debug)]
pub struct Index {
    db: Database,
    songs: HashMap<String, Song>,
    /// Covers and lyrics files ([`is_sidecar`]), by `root \0 path`.
    sidecars: HashMap<String, Entry>,
}

fn sidecar_key(e: &Entry) -> String {
    format!("{}\0{}", e.root, e.path)
}

fn db<E: Into<redb::Error>>(e: E) -> Error {
    Error::Index(e.into().to_string())
}

impl Index {
    /// Open the index at `path`, or create it.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| Error::Index(e.to_string()))?;
        }
        let db = Database::create(path).map_err(db)?;
        let mut index = Self {
            db,
            songs: HashMap::new(),
            sidecars: HashMap::new(),
        };
        index.load()?;
        Ok(index)
    }

    fn load(&mut self) -> Result<()> {
        let txn = self.db.begin_write().map_err(db)?;
        {
            let mut meta = txn.open_table(META).map_err(db)?;
            let version = meta.get("version").map_err(db)?.map(|v| v.value());
            let reread = matches!(version, Some(1 | 2));
            if version != Some(VERSION) && !reread {
                txn.delete_table(SONGS).map_err(db)?;
                txn.delete_table(SIDECARS).map_err(db)?;
            }
            meta.insert("version", VERSION).map_err(db)?;
            let mut songs = txn.open_table(SONGS).map_err(db)?;
            txn.open_table(SIDECARS).map_err(db)?;
            if reread {
                // Marked as changed in the file, with the new version: what a scan cut short
                // or never run leaves stays marked. The next scan keeps when each was added.
                let mut marked = Vec::new();
                for row in songs.iter().map_err(db)? {
                    let (id, value) = row.map_err(db)?;
                    if let Ok(mut song) = serde_json::from_slice::<Song>(value.value()) {
                        song.entry.modified = i64::MIN;
                        marked.push((id.value().to_string(), song));
                    }
                }
                for (id, song) in marked {
                    let value =
                        serde_json::to_vec(&song).map_err(|e| Error::Index(e.to_string()))?;
                    songs.insert(id.as_str(), value.as_slice()).map_err(db)?;
                }
            }
        }
        txn.commit().map_err(db)?;

        let txn = self.db.begin_read().map_err(db)?;
        let table = txn.open_table(SONGS).map_err(db)?;
        for row in table.iter().map_err(db)? {
            let (id, value) = row.map_err(db)?;
            match serde_json::from_slice::<Song>(value.value()) {
                Ok(song) => {
                    self.songs.insert(id.value().to_string(), song);
                }
                Err(e) => tracing::warn!("index: dropping {}: {e}", id.value()),
            }
        }
        let table = txn.open_table(SIDECARS).map_err(db)?;
        for row in table.iter().map_err(db)? {
            let (key, value) = row.map_err(db)?;
            if let Ok(entry) = serde_json::from_slice::<Entry>(value.value()) {
                self.sidecars.insert(key.value().to_string(), entry);
            }
        }
        Ok(())
    }

    /// The covers and lyrics files found beside the songs.
    pub fn sidecars(&self) -> impl Iterator<Item = &Entry> {
        self.sidecars.values()
    }

    pub fn len(&self) -> usize {
        self.songs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.songs.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<&Song> {
        self.songs.get(id)
    }

    pub fn songs(&self) -> impl Iterator<Item = &Song> {
        self.songs.values()
    }

    /// The songs whose tags could not be read, by where they are.
    pub fn unreadable(&self) -> Vec<&Song> {
        let mut songs: Vec<&Song> = self
            .songs
            .values()
            .filter(|s| s.unreadable.is_some())
            .collect();
        songs.sort_by(|a, b| a.entry.location.cmp(&b.entry.location));
        songs
    }

    /// How many of `entries` a [`scan`](Self::scan) reads: the music files that are new or
    /// changed.
    pub fn to_read(&self, entries: &[Entry]) -> usize {
        entries
            .iter()
            .filter(|e| is_audio(&e.path))
            .filter(|e| {
                self.songs
                    .get(&song_id(&e.root, &e.path))
                    .is_none_or(|s| s.entry != **e)
            })
            .count()
    }

    /// Bring the songs of `roots` up to date with `entries`, the complete listing of those
    /// folders: new and changed files are read with `open`, songs no longer listed go. Files
    /// whose size and time did not change are not opened. Songs of other folders stay.
    pub fn scan<R, F>(
        &mut self,
        roots: &[String],
        entries: Vec<Entry>,
        now: i64,
        mut open: F,
    ) -> Result<ScanReport>
    where
        R: Read + Seek + Send + Sync,
        F: FnMut(&Entry) -> std::io::Result<R>,
    {
        let mut report = ScanReport::default();
        let mut seen = HashSet::new();
        let mut pending: Vec<Song> = Vec::new();
        let others = self
            .songs
            .values()
            .filter(|s| !roots.contains(&s.entry.root))
            .count();
        let (sidecars, entries): (Vec<Entry>, Vec<Entry>) =
            entries.into_iter().partition(|e| is_sidecar(&e.path));
        self.update_sidecars(roots, sidecars)?;
        for entry in entries.into_iter().filter(|e| is_audio(&e.path)) {
            if entry.path.len() > MAX_PATH || entry.location.len() > MAX_PATH {
                continue;
            }
            if !roots.contains(&entry.root) || others + seen.len() >= MAX_SONGS {
                continue;
            }
            let id = song_id(&entry.root, &entry.path);
            if !seen.insert(id.clone()) {
                continue;
            }
            let old = self.songs.get(&id);
            if old.is_some_and(|s| s.entry == entry) {
                report.unchanged += 1;
                continue;
            }
            let name = entry
                .path
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_string();
            let (tags, unreadable) = match open(&entry)
                .map_err(|e| Error::Tags(e.to_string()))
                .and_then(|r| tags::read(r, &name))
            {
                Ok(tags) => (tags, None),
                Err(e) => {
                    tracing::warn!("cannot read the tags of {}: {e}", entry.location);
                    report.unreadable.push(entry.location.clone());
                    let reason = match e {
                        Error::Tags(r) | Error::Index(r) | Error::Write(r) => r,
                    };
                    (Tags::default(), Some(reason))
                }
            };
            match old {
                Some(_) => report.updated += 1,
                None => report.added += 1,
            }
            let added = old.map_or(now, |s| s.added);
            pending.push(Song {
                id,
                entry,
                tags,
                added,
                unreadable,
            });
            if pending.len() >= COMMIT_EVERY {
                self.write(std::mem::take(&mut pending), &[])?;
            }
        }
        let gone: Vec<String> = self
            .songs
            .values()
            .filter(|s| roots.contains(&s.entry.root) && !seen.contains(&s.id))
            .map(|s| s.id.clone())
            .collect();
        report.removed = gone.len();
        self.write(pending, &gone)?;
        Ok(report)
    }

    /// Replace the sidecars of `roots` with `found`.
    fn update_sidecars(&mut self, roots: &[String], found: Vec<Entry>) -> Result<()> {
        let found: HashMap<String, Entry> = found
            .into_iter()
            .filter(|e| {
                roots.contains(&e.root) && e.path.len() <= MAX_PATH && e.location.len() <= MAX_PATH
            })
            .take(MAX_SONGS)
            .map(|e| (sidecar_key(&e), e))
            .collect();
        let gone: Vec<String> = self
            .sidecars
            .iter()
            .filter(|(k, e)| roots.contains(&e.root) && !found.contains_key(*k))
            .map(|(k, _)| k.clone())
            .collect();
        let new: Vec<(String, Entry)> = found
            .into_iter()
            .filter(|(k, e)| self.sidecars.get(k) != Some(e))
            .collect();
        if gone.is_empty() && new.is_empty() {
            return Ok(());
        }
        let txn = self.db.begin_write().map_err(db)?;
        {
            let mut table = txn.open_table(SIDECARS).map_err(db)?;
            for k in &gone {
                table.remove(k.as_str()).map_err(db)?;
            }
            for (k, e) in &new {
                let json = serde_json::to_vec(e).map_err(|e| Error::Index(e.to_string()))?;
                table.insert(k.as_str(), json.as_slice()).map_err(db)?;
            }
        }
        txn.commit().map_err(db)?;
        for k in gone {
            self.sidecars.remove(&k);
        }
        self.sidecars.extend(new);
        Ok(())
    }

    /// Forget every song of a library folder.
    /// Take the tags of a song the app just wrote, and its new size; the next scan reads it
    /// once more if its time changed.
    pub fn retag(&mut self, id: &str, tags: Tags, size: u64) -> Result<()> {
        let Some(old) = self.songs.get(id) else {
            return Ok(());
        };
        let mut song = old.clone();
        song.tags = tags;
        song.entry.size = size;
        song.unreadable = None;
        self.write(vec![song], &[])
    }

    pub fn remove_root(&mut self, root: &str) -> Result<usize> {
        self.update_sidecars(&[root.to_string()], Vec::new())?;
        let gone: Vec<String> = self
            .songs
            .values()
            .filter(|s| s.entry.root == root)
            .map(|s| s.id.clone())
            .collect();
        self.write(Vec::new(), &gone)?;
        Ok(gone.len())
    }

    fn write(&mut self, songs: Vec<Song>, gone: &[String]) -> Result<()> {
        if songs.is_empty() && gone.is_empty() {
            return Ok(());
        }
        let txn = self.db.begin_write().map_err(db)?;
        {
            let mut table = txn.open_table(SONGS).map_err(db)?;
            for song in &songs {
                let json = serde_json::to_vec(song).map_err(|e| Error::Index(e.to_string()))?;
                table
                    .insert(song.id.as_str(), json.as_slice())
                    .map_err(db)?;
            }
            for id in gone {
                table.remove(id.as_str()).map_err(db)?;
            }
        }
        txn.commit().map_err(db)?;
        for id in gone {
            self.songs.remove(id);
        }
        for song in songs {
            self.songs.insert(song.id.clone(), song);
        }
        Ok(())
    }
}

/// List the audio files and their [sidecars](is_sidecar) below `dir` for [`Index::scan`], with
/// `root` as their library folder.
/// Hidden files and folders are left out, links are not followed; at most [`MAX_SONGS`] files
/// and 32 folders deep.
pub fn walk(dir: &Path, root: &str) -> Vec<Entry> {
    const MAX_DEPTH: usize = 32;
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new(), 0usize)];
    while let Some((path, rel, depth)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&path) else {
            continue;
        };
        for item in read.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(kind) = item.file_type() else { continue };
            let child = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if kind.is_dir() && depth < MAX_DEPTH {
                stack.push((item.path(), child, depth + 1));
            } else if kind.is_file()
                && (is_audio(&name) || is_sidecar(&name))
                && out.len() < 2 * MAX_SONGS
            {
                let Ok(meta) = item.metadata() else { continue };
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
                out.push(Entry {
                    root: root.to_string(),
                    path: child,
                    location: item.path().to_string_lossy().into_owned(),
                    size: meta.len(),
                    modified,
                });
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// File endings of the formats the engine plays.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "opus", "m4a", "m4b", "mp4", "aac", "alac", "wav", "aif", "aiff",
    "aifc", "mka", "webm",
];

/// Files beside the songs that the library uses: covers (`cover.jpg`, `folder.png`, …) and
/// lyrics (`.lrc`).
pub fn is_sidecar(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit('/').next().unwrap_or(name).rsplit_once('.') else {
        return false;
    };
    let ext = ext.to_ascii_lowercase();
    ext == "lrc"
        || (matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp")
            && COVER_NAMES.iter().any(|c| c.eq_ignore_ascii_case(stem)))
}

/// Names of cover pictures in a folder, the preferred first.
pub const COVER_NAMES: &[&str] = &["cover", "folder", "front", "album", "albumart"];

/// Whether a file name ends in one of [`AUDIO_EXTENSIONS`].
pub fn is_audio(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| AUDIO_EXTENSIONS.iter().any(|a| a.eq_ignore_ascii_case(ext)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn entry(root: &str, path: &str, size: u64) -> Entry {
        Entry {
            root: root.into(),
            path: path.into(),
            location: format!("{root}/{path}"),
            size,
            modified: 1,
        }
    }

    fn no_audio(_: &Entry) -> std::io::Result<Cursor<Vec<u8>>> {
        Ok(Cursor::new(Vec::new()))
    }

    #[test]
    fn ids_are_stable_and_distinct() {
        assert_eq!(song_id("r", "a.mp3"), song_id("r", "a.mp3"));
        assert_ne!(song_id("r", "a.mp3"), song_id("r2", "a.mp3"));
        assert_ne!(song_id("ra", "b"), song_id("r", "ab"));
        assert!(song_id("r", "a").starts_with("local:"));
    }

    #[test]
    fn scans_only_what_changed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.redb");
        let roots = vec!["r".to_string()];
        let mut index = Index::open(&path).unwrap();
        let report = index
            .scan(
                &roots,
                vec![entry("r", "a.mp3", 1), entry("r", "b.mp3", 1)],
                10,
                no_audio,
            )
            .unwrap();
        assert_eq!((report.added, report.unreadable.len()), (2, 2));

        let mut opened = Vec::new();
        let report = index
            .scan(
                &roots,
                vec![
                    entry("r", "a.mp3", 1),
                    entry("r", "b.mp3", 2),
                    entry("x", "c.mp3", 1),
                ],
                20,
                |e: &Entry| {
                    opened.push(e.path.clone());
                    no_audio(e)
                },
            )
            .unwrap();
        assert_eq!(opened, ["b.mp3"]);
        assert_eq!((report.unchanged, report.updated, report.added), (1, 1, 0));
        let b = index.get(&song_id("r", "b.mp3")).unwrap();
        assert_eq!((b.entry.size, b.added), (2, 10));

        // Kept on disk.
        drop(index);
        let mut index = Index::open(&path).unwrap();
        assert_eq!(index.len(), 2);
        let report = index
            .scan(&roots, vec![entry("r", "b.mp3", 2)], 30, no_audio)
            .unwrap();
        assert_eq!(report.removed, 1);
        assert!(index.get(&song_id("r", "a.mp3")).is_none());
        assert_eq!(index.remove_root("r").unwrap(), 1);
        assert!(index.is_empty());
    }

    #[test]
    fn remembers_the_files_it_could_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.redb");
        let roots = vec!["r".to_string()];
        let mut index = Index::open(&path).unwrap();
        index
            .scan(&roots, vec![entry("r", "b.mp3", 1)], 0, no_audio)
            .unwrap();
        let unreadable = |i: &Index| -> Vec<(String, bool)> {
            i.unreadable()
                .iter()
                .map(|s| (s.entry.location.clone(), s.unreadable.is_some()))
                .collect()
        };
        assert_eq!(unreadable(&index), [("r/b.mp3".into(), true)]);

        // Across a restart and a scan that reads nothing.
        drop(index);
        let mut index = Index::open(&path).unwrap();
        let report = index
            .scan(&roots, vec![entry("r", "b.mp3", 1)], 0, no_audio)
            .unwrap();
        assert!(report.unreadable.is_empty());
        assert_eq!(unreadable(&index).len(), 1);

        // Gone from the list once the file is.
        index.scan(&roots, Vec::new(), 0, no_audio).unwrap();
        assert!(index.unreadable().is_empty());
    }

    #[test]
    fn an_older_index_reads_every_file_again_and_keeps_when_it_was_added() {
        // 1: before the reasons for unreadable tags; 2: before tags lost the marks that turn
        // text around.
        for old in [1, 2] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("index.redb");
            let roots = vec!["r".to_string()];
            let mut index = Index::open(&path).unwrap();
            index
                .scan(&roots, vec![entry("r", "a.mp3", 1)], 10, no_audio)
                .unwrap();
            // As the old version wrote it: no reason for the tags it could not read.
            let mut song = index.get(&song_id("r", "a.mp3")).unwrap().clone();
            song.unreadable = None;
            index.write(vec![song], &[]).unwrap();
            let txn = index.db.begin_write().unwrap();
            txn.open_table(META)
                .unwrap()
                .insert("version", old)
                .unwrap();
            txn.commit().unwrap();
            drop(index);

            // Opened and closed again before a scan: still to be read.
            for _ in 0..2 {
                let index = Index::open(&path).unwrap();
                assert_eq!(index.len(), 1, "version {old}");
                assert_eq!(index.to_read(&[entry("r", "a.mp3", 1)]), 1, "version {old}");
            }
            let mut index = Index::open(&path).unwrap();
            index
                .scan(&roots, vec![entry("r", "a.mp3", 1)], 20, no_audio)
                .unwrap();
            let a = index.get(&song_id("r", "a.mp3")).unwrap();
            assert_eq!((a.added, a.unreadable.is_some()), (10, true));
            drop(index);
            let index = Index::open(&path).unwrap();
            assert_eq!(index.to_read(&[entry("r", "a.mp3", 1)]), 0);
        }
    }

    #[test]
    fn other_folders_stay() {
        let dir = tempfile::tempdir().unwrap();
        let mut index = Index::open(&dir.path().join("i.redb")).unwrap();
        index
            .scan(&["a".into()], vec![entry("a", "1.mp3", 1)], 0, no_audio)
            .unwrap();
        index
            .scan(&["b".into()], vec![entry("b", "1.mp3", 1)], 0, no_audio)
            .unwrap();
        assert_eq!(index.len(), 2);
    }

    #[test]
    fn keeps_sidecars() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("i.redb");
        let mut index = Index::open(&path).unwrap();
        let roots = vec!["r".to_string()];
        let listing = vec![
            entry("r", "A/1.mp3", 1),
            entry("r", "A/Cover.JPG", 1),
            entry("r", "A/1.lrc", 1),
            entry("r", "A/notes.txt", 1),
        ];
        index.scan(&roots, listing, 0, no_audio).unwrap();
        assert_eq!(
            index.len(),
            1,
            "the text file is no song, the sidecars neither"
        );
        drop(index);
        let mut index = Index::open(&path).unwrap();
        let mut paths: Vec<_> = index.sidecars().map(|e| e.path.as_str()).collect();
        paths.sort();
        assert_eq!(paths, ["A/1.lrc", "A/Cover.JPG"]);
        index
            .scan(&roots, vec![entry("r", "A/1.lrc", 1)], 0, no_audio)
            .unwrap();
        assert_eq!(index.sidecars().count(), 1);
        index.remove_root("r").unwrap();
        assert_eq!(index.sidecars().count(), 0);
    }

    #[test]
    fn knows_audio_files() {
        assert!(is_sidecar("x/Folder.png"));
        assert!(is_sidecar("song.LRC"));
        assert!(!is_sidecar("booklet.jpg"));
        assert!(is_audio("a.FLAC"));
        assert!(is_audio("x.y.opus"));
        assert!(!is_audio("cover.jpg"));
        assert!(!is_audio("mp3"));
    }
}

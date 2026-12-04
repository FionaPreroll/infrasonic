// SPDX-License-Identifier: GPL-3.0-only
//! From songs to what a player shows: artists, albums, songs and folders, also for poor tags.
//!
//! - A value missing from the tags comes from the path ([`crate::infer`]) and is marked as
//!   [`Inferred`]; nothing is written to the files.
//! - Guests after "feat." go to the main artist; "A & B" too, if A also has songs of their
//!   own. Names that differ only in case, spaces or Unicode form are one artist or album.
//! - An album is a compilation if its album artist says so ("Various Artists"), else if its
//!   compilation flag is set, else if its songs lie in one folder without an album artist and
//!   name more than two artists.
//! - Albums of the same name are one album only if their album artist is the same; a
//!   compilation is one album per folder. Disc folders (`CD1`, `CD2`) count as their album's.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::index::{COVER_NAMES, Entry, Song, fnv1a};
use crate::infer::from_path;
use crate::text::{first_of_joined, key, means_various, natural_cmp, sort_key, split_featuring};

/// The artist of songs and albums with no artist anywhere.
pub const UNKNOWN_ARTIST_ID: &str = "local-artist:unknown";
/// The artist of all compilations.
pub const VARIOUS_ARTISTS_ID: &str = "local-artist:various";

/// Which values of a song come from its path, not from its tags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Inferred {
    pub title: bool,
    pub artist: bool,
    pub album: bool,
    pub track: bool,
    pub disc: bool,
    pub year: bool,
}

impl Inferred {
    pub fn any(&self) -> bool {
        self.title || self.artist || self.album || self.track || self.disc || self.year
    }
}

/// A song as the library shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalSong {
    pub id: String,
    pub root: String,
    pub path: String,
    pub location: String,
    pub title: String,
    /// The artist credit as written, e.g. `Ada feat. Bo`.
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_id: String,
    /// The artists the song is listed under; [`UNKNOWN_ARTIST_ID`] if none is known.
    pub artist_ids: Vec<String>,
    /// Guests: the song appears on their page under "Also on".
    pub guest_ids: Vec<String>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub year: Option<i32>,
    pub genres: Vec<String>,
    pub duration: Option<f64>,
    pub format: Option<String>,
    pub bit_rate: Option<u32>,
    pub size: u64,
    pub added: i64,
    pub inferred: Inferred,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Album {
    pub id: String,
    /// `None` for the songs of an artist that belong to no album.
    pub name: Option<String>,
    /// `None` for compilations and unknown artists.
    pub artist: Option<String>,
    /// [`VARIOUS_ARTISTS_ID`] for compilations.
    pub artist_id: String,
    pub compilation: bool,
    pub year: Option<i32>,
    pub genre: Option<String>,
    /// In play order: by disc, track number and file name.
    pub songs: Vec<String>,
    pub duration: f64,
    /// The newest `added` of its songs.
    pub added: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Artist {
    pub id: String,
    /// `None` for [`UNKNOWN_ARTIST_ID`] and [`VARIOUS_ARTISTS_ID`]; the player names them.
    pub name: Option<String>,
    /// Their albums, oldest first.
    pub albums: Vec<String>,
    /// Albums of others with songs of theirs.
    pub appears_on: Vec<String>,
    /// All their songs, also as a guest, in album order.
    pub songs: Vec<String>,
}

/// A folder of the library: `path` is relative to `root`, empty for the library folder itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Folder {
    pub root: String,
    pub path: String,
    pub name: String,
    /// Paths of the folders inside, by name.
    pub folders: Vec<String>,
    /// Ids of the songs directly inside, by file name.
    pub songs: Vec<String>,
}

/// The whole library, grouped.
#[derive(Debug, Clone, Default)]
pub struct Library {
    /// By title.
    pub songs: Vec<LocalSong>,
    /// By name; the songs without album last.
    pub albums: Vec<Album>,
    /// By name, without a leading "The"; unknown and various artists last.
    pub artists: Vec<Artist>,
    folders: HashMap<(String, String), Folder>,
    /// Album id → location of a cover picture in its folder.
    cover_files: HashMap<String, String>,
    /// Song id → location of its `.lrc` file.
    lyrics_files: HashMap<String, String>,
    song_at: HashMap<String, usize>,
    album_at: HashMap<String, usize>,
    artist_at: HashMap<String, usize>,
}

impl Library {
    pub fn song(&self, id: &str) -> Option<&LocalSong> {
        self.song_at.get(id).map(|i| &self.songs[*i])
    }

    pub fn album(&self, id: &str) -> Option<&Album> {
        self.album_at.get(id).map(|i| &self.albums[*i])
    }

    pub fn artist(&self, id: &str) -> Option<&Artist> {
        self.artist_at.get(id).map(|i| &self.artists[*i])
    }

    /// A folder; `path` empty for the library folder `root`.
    pub fn folder(&self, root: &str, path: &str) -> Option<&Folder> {
        self.folders.get(&(root.to_string(), path.to_string()))
    }

    /// Where the cover picture in the folder of an album is (`cover.jpg`, `folder.png`, …).
    pub fn cover_file(&self, album_id: &str) -> Option<&str> {
        self.cover_files.get(album_id).map(String::as_str)
    }

    /// Where the `.lrc` file of a song is: beside it, with the same name.
    pub fn lyrics_file(&self, song_id: &str) -> Option<&str> {
        self.lyrics_files.get(song_id).map(String::as_str)
    }

    /// The songs in a folder and all folders below, in the order the folder view shows them.
    pub fn songs_under(&self, root: &str, path: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![path.to_string()];
        while let Some(p) = stack.pop() {
            let Some(f) = self.folder(root, &p) else {
                continue;
            };
            out.extend(f.songs.iter().cloned());
            stack.extend(f.folders.iter().rev().cloned());
        }
        out
    }

    /// Group `songs`; `sidecars` are the covers and lyrics files beside them.
    pub fn build<'a>(
        songs: impl IntoIterator<Item = &'a Song>,
        sidecars: impl IntoIterator<Item = &'a Entry>,
    ) -> Self {
        let mut songs: Vec<Resolved> = songs.into_iter().map(resolve).collect();
        // The same library groups the same way, whatever order the songs come in.
        songs.sort_by(|a, b| (&a.song.root, &a.song.path).cmp(&(&b.song.root, &b.song.path)));
        split_joined_credits(&mut songs);
        let groups = group_albums(&songs);
        let mut lib = assemble(songs, groups);
        lib.find_sidecars(sidecars);
        lib
    }

    fn find_sidecars<'a>(&mut self, sidecars: impl IntoIterator<Item = &'a Entry>) {
        // root, folder → (lower-case file name, location)
        let mut by_dir: HashMap<(&str, &str), Vec<(String, &str)>> = HashMap::new();
        for e in sidecars {
            let (dir, name) = e.path.rsplit_once('/').unwrap_or(("", &e.path));
            by_dir
                .entry((&e.root, dir))
                .or_default()
                .push((name.to_lowercase(), &e.location));
        }
        for song in &self.songs {
            let (dir, name) = song.path.rsplit_once('/').unwrap_or(("", &song.path));
            let Some(files) = by_dir.get(&(song.root.as_str(), dir)) else {
                continue;
            };
            let stem = name
                .rsplit_once('.')
                .map_or(name, |(s, _)| s)
                .to_lowercase();
            if let Some((_, at)) = files.iter().find(|(n, _)| *n == format!("{stem}.lrc")) {
                self.lyrics_files.insert(song.id.clone(), (*at).to_string());
            }
        }
        for album in &self.albums {
            let Some(first) = album.songs.first().and_then(|id| self.song(id)) else {
                continue;
            };
            if album.name.is_none() {
                continue;
            }
            let own = first.path.rsplit_once('/').map_or("", |(d, _)| d);
            let album_dir = crate::infer::from_path(&first.path).album_dir;
            let cover = [own, album_dir.as_str()].into_iter().find_map(|dir| {
                let files = by_dir.get(&(first.root.as_str(), dir))?;
                COVER_NAMES.iter().find_map(|c| {
                    files
                        .iter()
                        .find(|(n, _)| {
                            n.rsplit_once('.')
                                .is_some_and(|(s, e)| s == *c && e != "lrc")
                        })
                        .map(|(_, at)| (*at).to_string())
                })
            });
            if let Some(cover) = cover {
                self.cover_files.insert(album.id.clone(), cover);
            }
        }
    }
}

/// A song with its values settled, before grouping.
struct Resolved {
    song: LocalSong,
    album_dir: String,
    /// The main artist names (credit split), keyed later.
    mains: Vec<String>,
    guests: Vec<String>,
    album_artists: Vec<String>,
    album_various: bool,
    compilation_flag: bool,
}

fn resolve(song: &Song) -> Resolved {
    let t = &song.tags;
    let p = from_path(&song.entry.path);
    let mut inferred = Inferred::default();
    let title = t.title.clone().unwrap_or_else(|| {
        inferred.title = true;
        p.title.clone()
    });
    let (artist, mut mains, mut guests) = if t.artists.is_empty() {
        inferred.artist = p.artist.is_some();
        let credit = p.artist.clone();
        let split = credit.as_deref().map(split_featuring);
        (
            credit,
            split.iter().map(|c| c.main.clone()).collect(),
            split.map(|c| c.guests).unwrap_or_default(),
        )
    } else {
        let mut mains = Vec::new();
        let mut guests = Vec::new();
        for (i, value) in t.artists.iter().enumerate() {
            let c = split_featuring(value);
            if i == 0 {
                mains.push(c.main);
            } else {
                guests.push(c.main);
            }
            guests.extend(c.guests);
        }
        (Some(t.artists.join(", ")), mains, guests)
    };
    // "feat. X" in the title.
    if let Some(inner) = title.rsplit_once('(').map(|(_, r)| r) {
        let c = split_featuring(&format!("_ {}", inner.trim_end_matches(')')));
        guests.extend(c.guests);
    }
    mains.retain(|m| !m.is_empty());
    guests.retain(|g| !g.is_empty() && !mains.iter().any(|m| key(m) == key(g)));

    let album = t.album.clone().or_else(|| {
        inferred.album = p.album.is_some();
        p.album.clone()
    });
    let track = t.track.or_else(|| {
        inferred.track = p.track.is_some();
        p.track
    });
    let disc = t.disc.or_else(|| {
        inferred.disc = p.disc.is_some();
        p.disc
    });
    let year = t.year.or_else(|| {
        inferred.year = p.year.is_some();
        p.year
    });
    let album_various = t.album_artists.iter().any(|a| means_various(a));
    let album_artists = t
        .album_artists
        .iter()
        .filter(|a| !means_various(a))
        .map(|a| split_featuring(a).main)
        .filter(|a| !a.is_empty())
        .collect();
    Resolved {
        song: LocalSong {
            id: song.id.clone(),
            root: song.entry.root.clone(),
            path: song.entry.path.clone(),
            location: song.entry.location.clone(),
            title,
            artist,
            album,
            album_id: String::new(),
            artist_ids: Vec::new(),
            guest_ids: Vec::new(),
            track,
            disc,
            year,
            genres: t.genres.clone(),
            duration: t.duration,
            format: t.format.clone(),
            bit_rate: t.bit_rate,
            size: song.entry.size,
            added: song.added,
            inferred,
        },
        album_dir: p.album_dir,
        mains,
        guests,
        album_artists,
        album_various,
        compilation_flag: t.compilation,
    }
}

/// "A & B" is A with B as a guest if A has songs of their own, else one artist (a duo, a band
/// like "Earth, Wind & Fire").
fn split_joined_credits(songs: &mut [Resolved]) {
    let solo: HashSet<String> = songs
        .iter()
        .flat_map(|s| s.mains.iter().chain(&s.album_artists))
        .filter(|m| first_of_joined(m).is_none())
        .map(|m| key(m))
        .collect();
    let split = |name: &str| -> Option<(String, Vec<String>)> {
        let (first, rest) = first_of_joined(name)?;
        solo.contains(&key(first)).then(|| {
            (
                first.to_string(),
                rest.into_iter().map(str::to_string).collect(),
            )
        })
    };
    for s in songs {
        let mut mains = Vec::new();
        for m in &s.mains {
            match split(m) {
                Some((first, rest)) => {
                    mains.push(first);
                    s.guests.extend(rest);
                }
                None => mains.push(m.clone()),
            }
        }
        s.mains = mains;
        for a in &mut s.album_artists {
            if let Some((first, _)) = split(a) {
                *a = first;
            }
        }
    }
}

/// An album as grouped, before it gets its id.
struct Group {
    name: Option<String>,
    /// The album artist's key and name; `None` for compilations and unknown artists.
    artist: Option<(String, String)>,
    compilation: bool,
    members: Vec<usize>,
}

fn most_common<'a>(names: impl IntoIterator<Item = &'a String>) -> Option<(String, String)> {
    let mut counts: BTreeMap<String, (usize, usize, &String)> = BTreeMap::new();
    for (order, name) in names.into_iter().enumerate() {
        let e = counts.entry(key(name)).or_insert((0, order, name));
        e.0 += 1;
    }
    counts
        .into_iter()
        .max_by(|a, b| a.1.0.cmp(&b.1.0).then(b.1.1.cmp(&a.1.1)))
        .map(|(k, (_, _, name))| (k, name.clone()))
}

fn group_albums(songs: &[Resolved]) -> Vec<Group> {
    // First by folder and album name; songs without album by their artist.
    let mut by_folder: BTreeMap<(String, String, String), Vec<usize>> = BTreeMap::new();
    let mut loose: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, s) in songs.iter().enumerate() {
        match &s.song.album {
            Some(album) => by_folder
                .entry((s.song.root.clone(), s.album_dir.clone(), key(album)))
                .or_default()
                .push(i),
            None => loose
                .entry(s.mains.first().map(|m| key(m)).unwrap_or_default())
                .or_default()
                .push(i),
        }
    }

    let mut groups: Vec<Group> = Vec::new();
    // Albums of one artist in several folders become one.
    let mut by_artist: HashMap<(String, String), usize> = HashMap::new();
    for ((_, _, album_key), members) in by_folder {
        let of = |i: &usize| &songs[*i];
        let name = members.iter().find_map(|i| of(i).song.album.clone());
        let tagged = most_common(members.iter().flat_map(|i| &of(i).album_artists));
        let various = members
            .iter()
            .any(|i| of(i).album_various || of(i).compilation_flag);
        let (artist, compilation) = match tagged {
            Some(a) => (Some(a), false),
            None if various => (None, true),
            None => {
                let mains: Vec<&String> =
                    members.iter().filter_map(|i| of(i).mains.first()).collect();
                let distinct: HashSet<String> = mains.iter().map(|m| key(m)).collect();
                if distinct.len() > 2 {
                    (None, true)
                } else {
                    (most_common(mains), false)
                }
            }
        };
        if let Some((artist_key, _)) = artist.as_ref().filter(|_| !compilation) {
            if let Some(&g) = by_artist.get(&(album_key.clone(), artist_key.clone())) {
                groups[g].members.extend(members);
                continue;
            }
            by_artist.insert((album_key, artist_key.clone()), groups.len());
        }
        groups.push(Group {
            name,
            artist,
            compilation,
            members,
        });
    }
    for (_, members) in loose {
        let artist = most_common(members.iter().filter_map(|i| songs[*i].mains.first()));
        groups.push(Group {
            name: None,
            artist,
            compilation: false,
            members,
        });
    }
    groups
}

fn artist_id(artist_key: &str) -> String {
    format!("local-artist:{:016x}", fnv1a([artist_key.as_bytes()]))
}

fn assemble(mut songs: Vec<Resolved>, groups: Vec<Group>) -> Library {
    // Artist names: the spelling used most.
    let mut spellings: HashMap<String, Vec<String>> = HashMap::new();
    for s in &songs {
        for name in s.mains.iter().chain(&s.guests).chain(&s.album_artists) {
            spellings.entry(key(name)).or_default().push(name.clone());
        }
    }
    let names: HashMap<String, String> = spellings
        .into_iter()
        .filter_map(|(k, mut v)| {
            // The most frequent spelling; of equally frequent ones the first in sort order.
            v.sort();
            let mut best: Option<(&String, usize)> = None;
            for run in v.chunk_by(|a, b| a == b) {
                if best.is_none_or(|(_, n)| run.len() > n) {
                    best = Some((&run[0], run.len()));
                }
            }
            best.map(|(name, _)| (k, name.clone()))
        })
        .collect();

    for s in &mut songs {
        let ids = |names: &[String]| -> Vec<String> {
            let mut out: Vec<String> = Vec::new();
            for n in names {
                let id = artist_id(&key(n));
                if !out.contains(&id) {
                    out.push(id);
                }
            }
            out
        };
        s.song.artist_ids = ids(&s.mains);
        if s.song.artist_ids.is_empty() {
            s.song.artist_ids.push(UNKNOWN_ARTIST_ID.to_string());
        }
        let guests = ids(&s.guests);
        s.song.guest_ids = guests
            .into_iter()
            .filter(|g| !s.song.artist_ids.contains(g))
            .collect();
    }

    let mut albums = Vec::with_capacity(groups.len());
    for mut g in groups {
        g.members.sort_by(|a, b| {
            let (a, b) = (&songs[*a].song, &songs[*b].song);
            (a.disc.unwrap_or(1), a.track.unwrap_or(u32::MAX))
                .cmp(&(b.disc.unwrap_or(1), b.track.unwrap_or(u32::MAX)))
                .then_with(|| natural_cmp(&a.path, &b.path))
        });
        let first = &songs[g.members[0]];
        let artist_id = match (&g.artist, g.compilation) {
            (_, true) => VARIOUS_ARTISTS_ID.to_string(),
            (Some((k, _)), false) => artist_id(k),
            (None, false) => UNKNOWN_ARTIST_ID.to_string(),
        };
        let album_key = g.name.as_deref().map(key).unwrap_or_default();
        let id = if g.compilation {
            let place = [
                first.song.root.as_bytes(),
                b"\0",
                first.album_dir.as_bytes(),
                b"\0",
                album_key.as_bytes(),
            ];
            format!("local-album:{:016x}", fnv1a(place))
        } else {
            format!(
                "local-album:{:016x}",
                fnv1a([album_key.as_bytes(), b"\0", artist_id.as_bytes()])
            )
        };
        let years: Vec<String> = g
            .members
            .iter()
            .filter_map(|i| songs[*i].song.year)
            .map(|y| y.to_string())
            .collect();
        let genres: Vec<String> = g
            .members
            .iter()
            .filter_map(|i| songs[*i].song.genres.first().cloned())
            .collect();
        let mut album = Album {
            id,
            name: g.name,
            artist: g
                .artist
                .filter(|_| !g.compilation)
                .map(|(k, n)| names.get(&k).cloned().unwrap_or(n)),
            artist_id,
            compilation: g.compilation,
            year: most_common(&years).and_then(|(y, _)| y.parse().ok()),
            genre: most_common(&genres).map(|(_, g)| g),
            songs: Vec::with_capacity(g.members.len()),
            duration: 0.0,
            added: 0,
        };
        for i in g.members {
            let s = &mut songs[i].song;
            s.album_id = album.id.clone();
            album.songs.push(s.id.clone());
            album.duration += s.duration.unwrap_or(0.0);
            album.added = album.added.max(s.added);
        }
        albums.push(album);
    }
    albums.sort_by(|a, b| match (&a.name, &b.name) {
        (Some(x), Some(y)) => natural_cmp(x, y).then_with(|| a.artist.cmp(&b.artist)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.artist.cmp(&b.artist),
    });

    let mut lib = Library::default();
    let mut artists: HashMap<String, Artist> = HashMap::new();
    fn artist<'m>(
        artists: &'m mut HashMap<String, Artist>,
        id: &str,
        name: Option<String>,
    ) -> &'m mut Artist {
        artists.entry(id.to_string()).or_insert_with(|| Artist {
            id: id.to_string(),
            name,
            albums: Vec::new(),
            appears_on: Vec::new(),
            songs: Vec::new(),
        })
    }
    let name_of = |id: &str, s: &Resolved| -> Option<String> {
        s.mains
            .iter()
            .chain(&s.guests)
            .find(|n| artist_id(&key(n)) == id)
            .map(|n| names.get(&key(n)).cloned().unwrap_or_else(|| n.clone()))
    };
    let at: HashMap<&str, usize> = songs
        .iter()
        .enumerate()
        .map(|(i, s)| (s.song.id.as_str(), i))
        .collect();
    for album in &albums {
        artist(&mut artists, &album.artist_id, album.artist.clone())
            .albums
            .push(album.id.clone());
        for sid in &album.songs {
            let s = &songs[at[sid.as_str()]];
            for id in s.song.artist_ids.iter().chain(&s.song.guest_ids) {
                let a = artist(&mut artists, id, name_of(id, s));
                a.songs.push(sid.clone());
                if *id != album.artist_id && !a.appears_on.contains(&album.id) {
                    a.appears_on.push(album.id.clone());
                }
            }
        }
    }
    let album_index: HashMap<&str, &Album> = albums.iter().map(|a| (a.id.as_str(), a)).collect();
    let mut artists: Vec<Artist> = artists.into_values().collect();
    for a in &mut artists {
        let by_year = |x: &String, y: &String| {
            let (x, y) = (album_index[x.as_str()], album_index[y.as_str()]);
            (x.name.is_none(), x.year).cmp(&(y.name.is_none(), y.year))
        };
        a.albums.sort_by(by_year);
        a.appears_on.sort_by(by_year);
        // Album order: their own albums first, then the others.
        let order: HashMap<&str, usize> = a
            .albums
            .iter()
            .chain(&a.appears_on)
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();
        let pos: HashMap<&String, usize> = albums
            .iter()
            .flat_map(|al| al.songs.iter().enumerate().map(move |(i, s)| (s, i)))
            .collect();
        a.songs.sort_by_key(|s| {
            let album = &songs[at[s.as_str()]].song.album_id;
            (
                order.get(album.as_str()).copied().unwrap_or(usize::MAX),
                pos.get(s).copied().unwrap_or(0),
            )
        });
    }
    artists.sort_by(|a, b| match (&a.name, &b.name) {
        (Some(x), Some(y)) => natural_cmp(x, y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.id.cmp(&b.id),
    });

    // Folders.
    for s in &songs {
        let (root, path) = (&s.song.root, &s.song.path);
        let dir = path.rsplit_once('/').map_or("", |(d, _)| d).to_string();
        lib.folder_entry(root, &dir).songs.push(s.song.id.clone());
        let mut child = dir;
        while !child.is_empty() {
            let parent = child.rsplit_once('/').map_or("", |(p, _)| p).to_string();
            let folders = &mut lib.folder_entry(root, &parent).folders;
            if folders.contains(&child) {
                break;
            }
            folders.push(child.clone());
            child = parent;
        }
    }
    let file_name = |id: &String| {
        songs[at[id.as_str()]]
            .song
            .path
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string()
    };
    for f in lib.folders.values_mut() {
        f.folders.sort_by(|a, b| {
            natural_cmp(
                a.rsplit('/').next().unwrap_or(a),
                b.rsplit('/').next().unwrap_or(b),
            )
        });
        f.songs
            .sort_by(|a, b| natural_cmp(&file_name(a), &file_name(b)));
    }

    let mut songs: Vec<LocalSong> = songs.into_iter().map(|s| s.song).collect();
    songs.sort_by(|a, b| {
        sort_key(&a.title)
            .cmp(&sort_key(&b.title))
            .then_with(|| a.id.cmp(&b.id))
    });
    lib.song_at = songs
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.clone(), i))
        .collect();
    lib.album_at = albums
        .iter()
        .enumerate()
        .map(|(i, a)| (a.id.clone(), i))
        .collect();
    lib.artist_at = artists
        .iter()
        .enumerate()
        .map(|(i, a)| (a.id.clone(), i))
        .collect();
    lib.songs = songs;
    lib.albums = albums;
    lib.artists = artists;
    lib
}

impl Library {
    fn folder_entry(&mut self, root: &str, path: &str) -> &mut Folder {
        self.folders
            .entry((root.to_string(), path.to_string()))
            .or_insert_with(|| Folder {
                root: root.to_string(),
                path: path.to_string(),
                name: path.rsplit('/').next().unwrap_or_default().to_string(),
                ..Folder::default()
            })
    }
}

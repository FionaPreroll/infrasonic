// SPDX-License-Identifier: GPL-3.0-only
//! The album page: the open album with its songs, played, starred and rated, and its cover shown large, copied and
//! saved. Its state is its own: nothing outside this module reaches its fields; the open album is read through
//! [`AlbumPage::open`], its songs through the song-list interface ([`AlbumPage::list`]).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use infrasonic_core::formats;
use infrasonic_subsonic as ss;
use rand::seq::SliceRandom;
use slint::{ComponentHandle, Image, ModelRc, VecModel};

use super::{Desktop, Msg, SongListMut, cover_id, join, song_row, toggle_star, with};
use crate::covers::{self, Pixels};
use crate::ui::{AlbumInfo, App, Library, Pick, Player, SongRow, Source, View};

/// The largest side of a cover shown over the window, and copied.
const ZOOM_SIDE: u32 = 2048;

/// The open album, and the song to pick in it once it is there; its cover shown large.
#[derive(Default)]
pub struct AlbumPage {
    open: Option<ss::Album>,
    songs: Rc<VecModel<SongRow>>,
    reveal: Option<String>,
    /// The number of the latest question for an album to open.
    asked: u64,
    /// The open album's cover shown large: as it came, to save, and its pixels, to copy; and the number of the
    /// latest question for it.
    zoomed: Option<(Vec<u8>, Pixels)>,
    zoom_asked: u64,
}

impl std::fmt::Debug for AlbumPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AlbumPage")
            .field("open", &self.open.as_ref().map(|a| &a.id))
            .field("reveal", &self.reveal)
            .finish_non_exhaustive()
    }
}

/// What comes back to the album page.
#[derive(Debug)]
pub enum AlbumMsg {
    /// The album to open.
    Open(u64, Result<ss::Album, String>),
    /// The open album's cover as it came, and made as large as the screen shows it.
    Zoom(u64, Result<(Vec<u8>, Pixels), String>),
}

impl AlbumPage {
    /// Give the window the model of the open album's songs.
    pub(super) fn attach(&self, lib: &Library) {
        lib.set_album_songs(ModelRc::from(Rc::clone(&self.songs)));
    }

    /// Drop the answer still to come with an album to open.
    pub(super) fn forget_asked(&mut self) {
        self.asked = 0;
    }

    /// The album open, if any.
    pub(super) fn open(&self) -> Option<&ss::Album> {
        self.open.as_ref()
    }

    /// The open album's songs and their rows (`Source::Album`).
    pub(super) fn list(&self) -> (&[ss::Child], &Rc<VecModel<SongRow>>) {
        (self.open.as_ref().map_or(&[][..], |a| &a.song), &self.songs)
    }

    /// The open album's songs, to change, and their rows.
    pub(super) fn list_mut(&mut self) -> SongListMut<'_> {
        (self.open.as_mut().map(|a| &mut a.song), &self.songs)
    }

    /// Show the cover `id` on the album page, if it is its (the path of covers that only `set_cover` paints).
    pub(super) fn head_cover(&self, app: &App, id: &str, image: &Image) {
        if let Some(a) = self.open.as_ref().filter(|a| cover_id(a) == id) {
            let lib = app.global::<Library>();
            let mut info = lib.get_album();
            if info.id == a.id.as_str() {
                info.cover = image.clone();
                lib.set_album(info);
            }
        }
    }
}

/// The songs of an album as they are listed and played: where it is in several formats, one format after the other,
/// with the name of each and the place of its first song.
pub(super) fn by_format(songs: Vec<ss::Child>) -> (Vec<ss::Child>, Vec<(usize, String)>) {
    let formats = formats::formats(&songs);
    if formats.is_empty() {
        return (songs, Vec::new());
    }
    let mut heads = Vec::new();
    let mut sorted = Vec::with_capacity(songs.len());
    for f in formats {
        heads.push((sorted.len(), f.name));
        sorted.extend(f.songs.iter().map(|&i| songs[i].clone()));
    }
    (sorted, heads)
}

/// The album page's callbacks.
pub(super) fn wire(app: &App, on: &dyn Fn() -> Weak<RefCell<Desktop>>) {
    let lib = app.global::<Library>();
    let w = on();
    lib.on_open(move |id| with(&w, move |d| d.open(&id)));
    let w = on();
    lib.on_album_play(move |i| with(&w, move |d| d.album_play(i as usize)));
    let w = on();
    lib.on_album_shuffle(move || with(&w, |d| d.album_shuffle()));
    let w = on();
    lib.on_album_star(move || with(&w, |d| d.album_star()));
    let w = on();
    lib.on_album_rate(move |n| with(&w, move |d| d.album_rate(n.clamp(0, 5) as u8)));
    let w = on();
    lib.on_album_song_star(move |i| with(&w, move |d| toggle_star(d, d.album_song(i as usize))));
    let w = on();
    lib.on_album_song_next(move |i| with(&w, move |d| d.play_next(d.album_song(i as usize))));
    let w = on();
    lib.on_enlarge(move || with(&w, |d| d.enlarge()));
    let w = on();
    lib.on_copy_cover(move || with(&w, |d| d.copy_cover()));
    let w = on();
    lib.on_save_cover(move || with(&w, |d| d.save_cover()));
}

impl Desktop {
    pub(super) fn album_msg(&mut self, msg: AlbumMsg) {
        match msg {
            AlbumMsg::Zoom(n, r) if n == self.album.zoom_asked => self.zoomed(r),
            AlbumMsg::Open(n, r) if n == self.album.asked => match r {
                Ok(album) => self.show_album(album),
                Err(e) => tracing::warn!("cannot open the album: {e}"),
            },
            // An answer to a question asked again since.
            AlbumMsg::Open(..) | AlbumMsg::Zoom(..) => {}
        }
    }

    /// Open the album `id`: of the local library now, of the server once it answers.
    pub fn open(&mut self, id: &str) {
        self.album.reveal = None;
        self.load_album(id);
    }

    /// Open the album `id` with the song `song` picked, and scrolled to.
    pub fn open_at(&mut self, id: &str, song: &str) {
        self.album.reveal = Some(song.to_string());
        self.load_album(id);
    }

    fn load_album(&mut self, id: &str) {
        if self.in_library(id) {
            match self.library.album(id) {
                Ok(a) => self.show_album(a),
                Err(e) => tracing::warn!("cannot open the album {id}: {e}"),
            }
        } else {
            let (c, id) = (self.catalogue(), id.to_string());
            self.album.asked = self.ask(
                async move { c.album(&id).await.map_err(|e| e.to_string()) },
                |n, r| Msg::Album(AlbumMsg::Open(n, r)),
            );
        }
    }

    fn show_album(&mut self, mut album: ss::Album) {
        let Some(app) = self.ui() else { return };
        let lib = app.global::<Library>();
        let seconds: u32 = album.song.iter().filter_map(|s| s.duration).sum();
        let cover = self.covers.get(cover_id(&album)).unwrap_or_default();
        lib.set_album(AlbumInfo {
            id: album.id.as_str().into(),
            title: album.name.as_str().into(),
            artist: album.artist.clone().unwrap_or_default().into(),
            artist_id: album.artist_id.as_deref().unwrap_or_default().into(),
            meta: join(&[
                album.year.map(|y| y.to_string()).unwrap_or_default(),
                album.genre.clone().unwrap_or_default(),
            ])
            .into(),
            songs: album.song.len() as i32,
            minutes: seconds.div_ceil(60) as i32,
            starred: album.starred.is_some(),
            rating: if !self.catalogue().can(&album.id).rate {
                -1
            } else {
                i32::from(album.user_rating.unwrap_or(0))
            },
            cover,
            offline: -1,
            kept: 0,
        });
        let heads;
        (album.song, heads) = by_format(album.song);
        let marks = self.marks();
        self.album.songs.set_vec(
            album
                .song
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let number = s.track.unwrap_or(i as u32 + 1).to_string();
                    let mut row = song_row(s, number, marks.of(&s.id));
                    if let Some((_, name)) = heads.iter().find(|(at, _)| *at == i) {
                        row.group = name.as_str().into();
                    }
                    row
                })
                .collect::<Vec<_>>(),
        );
        let reveal = self
            .album
            .reveal
            .take()
            .and_then(|id| album.song.iter().position(|s| s.id == id));
        self.album.open = Some(album);
        self.show_offline();
        if let Some(i) = reveal {
            self.pick(Source::Album, i, Pick::One);
            // The headings of the formats are as high as a song's line.
            let lines = i + heads.iter().filter(|(at, _)| *at <= i).count();
            lib.set_album_reveal(lines as i32);
        }
        if lib.get_view() != View::Album {
            lib.set_album_from(lib.get_view());
        }
        lib.set_view(View::Album);
        app.global::<Player>().set_visualizer(false);
    }

    /// Show the open album's cover large: the one of the page at once, the whole one once it is read.
    pub fn enlarge(&mut self) {
        let Some(app) = self.ui() else { return };
        let Some(cover) = self.album.open.as_ref().map(|a| cover_id(a).to_string()) else {
            return;
        };
        let lib = app.global::<Library>();
        lib.set_zoom_cover(Image::default());
        lib.set_copied(false);
        lib.set_zoom(true);
        self.album.zoomed = None;
        let catalogue = self.catalogue();
        self.album.zoom_asked = self.ask(
            async move {
                let bytes = catalogue
                    .cover(&cover, None)
                    .await
                    .map_err(|e| e.to_string())?;
                tokio::task::spawn_blocking(move || -> Result<_, String> {
                    let pixels = covers::small(&bytes, ZOOM_SIDE).ok_or("no picture")?;
                    Ok((bytes, pixels))
                })
                .await
                .map_err(|e| e.to_string())?
            },
            |n, r| Msg::Album(AlbumMsg::Zoom(n, r)),
        );
    }

    fn zoomed(&mut self, r: Result<(Vec<u8>, Pixels), String>) {
        let Some(app) = self.ui() else { return };
        match r {
            Ok((bytes, pixels)) => {
                app.global::<Library>()
                    .set_zoom_cover(Image::from_rgba8(pixels.clone()));
                self.album.zoomed = Some((bytes, pixels));
            }
            Err(e) => tracing::warn!("cannot read the cover: {e}"),
        }
    }

    /// Put the cover shown large on the clipboard, as a picture.
    pub fn copy_cover(&mut self) {
        let Some((_, pixels)) = &self.album.zoomed else {
            return;
        };
        let picture = arboard::ImageData {
            width: pixels.width() as usize,
            height: pixels.height() as usize,
            bytes: pixels.as_bytes().into(),
        };
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new()
                .inspect_err(|e| tracing::warn!("no clipboard: {e}"))
                .ok();
        }
        let Some(clipboard) = &mut self.clipboard else {
            return;
        };
        match clipboard.set_image(picture) {
            Ok(()) => {
                if let Some(app) = self.ui() {
                    app.global::<Library>().set_copied(true);
                }
            }
            Err(e) => tracing::warn!("cannot copy the cover: {e}"),
        }
    }

    /// Save the cover shown large as it came, where the system's dialog says, named after the album.
    pub fn save_cover(&self) {
        let Some((bytes, _)) = self.album.zoomed.clone() else {
            return;
        };
        let ext = image::guess_format(&bytes)
            .ok()
            .and_then(|f| f.extensions_str().first().copied())
            .unwrap_or("jpg");
        let album = self
            .album
            .open
            .as_ref()
            .map_or("cover", |a| a.name.as_str());
        let name: String = album
            .chars()
            .map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c })
            .collect();
        let name = format!("{name}.{ext}");
        let saved = std::thread::Builder::new()
            .name("save-cover".into())
            .spawn(move || {
                let Some(path) = rfd::FileDialog::new().set_file_name(name).save_file() else {
                    return;
                };
                if let Err(e) = std::fs::write(&path, bytes) {
                    tracing::warn!("cannot save the cover to {}: {e}", path.display());
                }
            });
        if let Err(e) = saved {
            tracing::warn!("no save dialog: {e}");
        }
    }

    pub fn album_play(&mut self, i: usize) {
        if let Some(a) = &self.album.open {
            self.play(&a.song, i);
        }
    }

    pub fn album_shuffle(&mut self) {
        if let Some(a) = &self.album.open {
            let mut songs = a.song.clone();
            songs.shuffle(&mut rand::rng());
            self.play(&songs, 0);
        }
    }

    pub fn album_star(&mut self) {
        let Some(album) = &self.album.open else {
            return;
        };
        let on = album.starred.is_none();
        if !self.favor(&album.id, ss::StarTarget::album(album.id.as_str()), on) {
            return;
        }
        if let Some(album) = &mut self.album.open {
            album.starred = on.then(|| "now".to_string());
        }
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            let mut info = lib.get_album();
            info.starred = on;
            lib.set_album(info);
        }
    }

    /// Rate the open album on the server (LIB-rating), 0 clearing it.
    pub fn album_rate(&mut self, rating: u8) {
        let Some(album) = &mut self.album.open else {
            return;
        };
        album.user_rating = Some(rating);
        let id = album.id.clone();
        self.rate(vec![id], rating);
        if let Some(app) = self.ui() {
            let lib = app.global::<Library>();
            let mut info = lib.get_album();
            info.rating = i32::from(rating);
            lib.set_album(info);
        }
    }

    pub fn album_song(&self, i: usize) -> Option<ss::Child> {
        self.album
            .open
            .as_ref()
            .and_then(|a| a.song.get(i))
            .cloned()
    }
}
